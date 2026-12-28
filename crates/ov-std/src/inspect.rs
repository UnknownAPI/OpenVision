//! Inspection tools built from reusable operations (M6-H): golden-image
//! comparison, surface inspection, distributed gap measurement, bead
//! inspection and presence (assembly) checks. See
//! docs/inspection-tools.md.
//!
//! The tools report evidence — difference images, defect masks, defect
//! regions as `std.blob`, statistics and a status — never a single pass or
//! fail: the workflow decides with its own tolerances. When the comparison
//! cannot be made (no registration, too little overlap) the evidence is
//! absent and the status says why; a rejected part and an invalid
//! inspection stay distinguishable.

use ov_core::{
    Affine2, EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    PixelFormat, PortId, Registrar, RegistryError, Shape, Type, TypeDefinition, TypeId, Value,
    VariantId, core_types, stateless,
};

use crate::caliper::{PairSettings, STATUS as CALIPER_STATUS, pair_probe_inputs, probe_pair};
use crate::fixtures::{FIXTURE, Fixture};
use crate::frames::Tf;
use crate::geometry::{P, POINT, POLYGON, ROTATED_RECTANGLE, as_p};
use crate::pattern::{f, field, number, optional, text};
use crate::segmentation::{BLOB, Connectivity, analyze, blob_value, label_components};

const CATEGORY: &str = "Inspection";

pub const GOLDEN_STATUS: TypeId = TypeId::from_static("std.golden_status");
pub const GOLDEN_STATISTICS: TypeId = TypeId::from_static("std.golden_statistics");
pub const REGISTRATION: TypeId = TypeId::from_static("std.golden_registration");
pub const BRIGHTNESS: TypeId = TypeId::from_static("std.golden_brightness");
pub const DEVIATION: TypeId = TypeId::from_static("std.deviation_polarity");
pub const DEFECT: TypeId = TypeId::from_static("std.defect");
pub const SURFACE_STATISTICS: TypeId = TypeId::from_static("std.surface_statistics");
pub const PRESENCE: TypeId = TypeId::from_static("std.presence_item");
pub const PRESENCE_STATE: TypeId = TypeId::from_static("std.presence_state");
pub const PRESENCE_MEASURE: TypeId = TypeId::from_static("std.presence_measure");
pub const WIDTH_SAMPLE: TypeId = TypeId::from_static("std.width_sample");
pub const WIDTH_STATISTICS: TypeId = TypeId::from_static("std.width_statistics");
pub const PATH_SEGMENT: TypeId = TypeId::from_static("std.path_segment");

/// Most calipers of one width tool.
const MAX_SAMPLES: i64 = 10_000;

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
    if !(tolerance.is_finite() && (0.0..=MAX_LEVEL).contains(&tolerance))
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

// ----------------------------------------------------------------- surface

struct SurfaceSettings {
    window: usize,
    tolerance: f64,
    min_area: u64,
    elongation: f64,
    scratch_length: f64,
}

fn read_surface(ctx: &ExecContext<'_>) -> Result<SurfaceSettings, NodeError> {
    let window: i64 = ctx.input("background_size")?;
    let tolerance: f64 = ctx.input("tolerance")?;
    let min_area: i64 = ctx.input("min_area")?;
    let elongation: f64 = ctx.input("scratch_elongation")?;
    let scratch_length: f64 = ctx.input("scratch_length")?;
    if !(3..=1001).contains(&window)
        || window % 2 == 0
        || !(tolerance.is_finite() && (0.0..=MAX_LEVEL).contains(&tolerance))
        || min_area < 1
        || !(elongation.is_finite() && elongation >= 1.0)
        || !(scratch_length.is_finite() && scratch_length >= 0.0)
    {
        return Err(NodeError::invalid_input(
            "Background Size must be odd, 3 to 1001; Tolerance 0 to 255; Minimum Area at \
             least 1; Scratch Elongation at least 1; Scratch Length not negative",
        )
        .with_code("value-out-of-range"));
    }
    Ok(SurfaceSettings {
        window: window as usize,
        tolerance,
        min_area: min_area as u64,
        elongation,
        scratch_length,
    })
}

/// Each inspected pixel minus the mean of the inspected pixels in the
/// window around it (summed-area tables); NaN where not inspected.
fn deviation(image: &Image, care: Option<&Image>, window: usize) -> Vec<f64> {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let inspected = |x: usize, y: usize| care.is_none_or(|c| c.row(y)[x] != 0);
    // Tables of sums and counts, (w + 1) × (h + 1).
    let mut sum = vec![0.0f64; (w + 1) * (h + 1)];
    let mut count = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let row = image.row(y);
        let (mut rs, mut rc) = (0.0, 0u32);
        for (x, &value) in row.iter().enumerate().take(w) {
            if inspected(x, y) {
                rs += f64::from(value);
                rc += 1;
            }
            let i = (y + 1) * (w + 1) + x + 1;
            sum[i] = sum[i - (w + 1)] + rs;
            count[i] = count[i - (w + 1)] + rc;
        }
    }
    let r = window / 2;
    let mut out = vec![f64::NAN; w * h];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
        let row = image.row(y);
        for x in 0..w {
            if !inspected(x, y) {
                continue;
            }
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let at = |x: usize, y: usize| y * (w + 1) + x;
            let s = sum[at(x1, y1)] - sum[at(x0, y1)] - sum[at(x1, y0)] + sum[at(x0, y0)];
            let n = count[at(x1, y1)] + count[at(x0, y0)] - count[at(x0, y1)] - count[at(x1, y0)];
            if n > 0 {
                out[y * w + x] = f64::from(row[x]) - s / f64::from(n);
            }
        }
    }
    out
}

fn surface(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    gray(&image, "the image")?;
    let care = match optional(ctx.input_value("care")?) {
        Some(Value::Image(care)) => {
            gray(care, "the care mask")?;
            if (care.width(), care.height()) != (image.width(), image.height()) {
                return Err(
                    NodeError::invalid_input("the care mask must have the image's size")
                        .with_code("size-mismatch"),
                );
            }
            Some(care.clone())
        }
        _ => None,
    };
    let set = read_surface(ctx)?;
    // Only care pixels are inspected, and each one's background is the
    // mean of the care pixels around it: the bounding box of the care
    // mask holds everything the result depends on. One pixel more on each
    // side (inside the image) keeps a defect off the edge of the region
    // unless it touches the image's own edge, so every output is what the
    // whole image gives (`surface_on_the_care_region_equals_the_whole_image`).
    let (w, h) = (image.width(), image.height());
    let window = care.as_ref().and_then(care_box).unwrap_or((0, 0, w, h));
    let (region, region_care) = if window == (0, 0, w, h) {
        (image.clone(), care.clone())
    } else {
        (
            crop_pixels(&image, window)?,
            care.as_ref().map(|c| crop_pixels(c, window)).transpose()?,
        )
    };
    let found = inspect_surface(&region, region_care.as_ref(), &set, ctx.cancellation())?;
    let (contrast, mask) = if window == (0, 0, w, h) {
        (found.contrast, found.mask)
    } else {
        (
            embed(&image, window, &found.contrast)?,
            embed(&image, window, &found.mask)?,
        )
    };
    ctx.set_output(
        "defects",
        Value::list(DEFECT.into(), found.defects)
            .map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("mask", Value::Image(mask))?;
    ctx.set_output("contrast", Value::Image(contrast))?;
    ctx.set_output("statistics", found.statistics)
}

/// The pixels `x0..x1` × `y0..y1` of the image that contain every non-zero
/// pixel of `care`, one pixel larger on each side where the image allows;
/// `None` if no pixel is set.
fn care_box(care: &Image) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for (y, row) in care.rows().enumerate() {
        let first = row.iter().position(|&v| v != 0);
        let last = row.iter().rposition(|&v| v != 0);
        if let (Some(a), Some(b)) = (first, last) {
            x0 = x0.min(a as u32);
            x1 = x1.max(b as u32 + 1);
            y0 = y0.min(y as u32);
            y1 = y1.max(y as u32 + 1);
        }
    }
    (x1 > x0).then(|| {
        (
            x0.saturating_sub(1),
            y0.saturating_sub(1),
            (x1 + 1).min(care.width()),
            (y1 + 1).min(care.height()),
        )
    })
}

/// The pixels `x0..x1` × `y0..y1` of a one-channel 8-bit image, placed
/// where they are in the image's frame.
fn crop_pixels(image: &Image, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> Result<Image, NodeError> {
    let mut data = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
    for row in image.rows().skip(y0 as usize).take((y1 - y0) as usize) {
        data.extend_from_slice(&row[x0 as usize..x1 as usize]);
    }
    Ok(Image::from_vec(x1 - x0, y1 - y0, PixelFormat::Gray8, data)
        .map_err(|e| NodeError::internal(e.to_string()))?
        .derived_from(image)
        .with_spatial(
            image
                .spatial()
                .resampled(&ov_core::Affine2::translation(f64::from(x0), f64::from(y0))),
        ))
}

/// A one-channel image the size of `like`, zero but for `region` (the
/// pixels of `window`).
fn embed(
    like: &Image,
    (x0, y0, x1, y1): (u32, u32, u32, u32),
    region: &Image,
) -> Result<Image, NodeError> {
    let (w, h) = (like.width() as usize, like.height() as usize);
    let mut data = vec![0u8; w * h];
    for (row, y) in region.rows().zip(y0 as usize..y1 as usize) {
        data[y * w + x0 as usize..y * w + x1 as usize].copy_from_slice(&row[..(x1 - x0) as usize]);
    }
    Ok(
        Image::from_vec(like.width(), like.height(), PixelFormat::Gray8, data)
            .map_err(|e| NodeError::internal(e.to_string()))?
            .derived_from(like),
    )
}

struct SurfaceFound {
    contrast: Image,
    mask: Image,
    defects: Vec<Value>,
    statistics: Value,
}

/// The surface inspection of `image` (the whole image or the care region).
fn inspect_surface(
    image: &Image,
    care: Option<&Image>,
    set: &SurfaceSettings,
    cancel: &ov_core::CancellationToken,
) -> Result<SurfaceFound, NodeError> {
    let d = deviation(image, care, set.window);
    if cancel.is_cancelled() {
        return Err(NodeError::cancelled());
    }
    let (w, h) = (image.width(), image.height());
    let image_error = |e: ov_core::ImageError| NodeError::internal(e.to_string());
    let contrast: Vec<u8> = d
        .iter()
        .map(|v| {
            if v.is_nan() {
                0
            } else {
                v.abs().round().min(MAX_LEVEL) as u8
            }
        })
        .collect();
    let contrast = Image::from_vec(w, h, PixelFormat::Gray8, contrast)
        .map_err(image_error)?
        .derived_from(image);
    let inspected = d.iter().filter(|v| !v.is_nan()).count();
    let mean_deviation = if inspected == 0 {
        0.0
    } else {
        d.iter()
            .filter(|v| !v.is_nan())
            .map(|v| v.abs())
            .sum::<f64>()
            / inspected as f64
    };
    let mut defects = Vec::new();
    let mut keep_mask = vec![0u8; d.len()];
    let (mut bright, mut dark, mut scratches, mut defect_pixels) = (0i64, 0i64, 0i64, 0u64);
    for brighter in [true, false] {
        let mask: Vec<u8> = d
            .iter()
            .map(|&v| {
                let deviates = if brighter {
                    v > set.tolerance
                } else {
                    -v > set.tolerance
                };
                if deviates { 255 } else { 0 }
            })
            .collect();
        let mask = Image::from_vec(w, h, PixelFormat::Gray8, mask)
            .map_err(image_error)?
            .derived_from(image);
        let labels = label_components(&mask, Connectivity::Eight)?;
        let blobs = analyze(&labels, &mask, Some(&contrast), Connectivity::Eight)?;
        let mut keep = vec![false; labels.count.max(0) as usize + 1];
        for blob in blobs.iter().filter(|b| b.pixel_count >= set.min_area) {
            keep[blob.label as usize] = true;
            defect_pixels += blob.pixel_count;
            let scratch =
                blob.aspect_ratio() >= set.elongation && blob.width() >= set.scratch_length;
            let kind = match (scratch, brighter) {
                (true, _) => {
                    scratches += 1;
                    "scratch"
                }
                (false, true) => {
                    bright += 1;
                    "bright_spot"
                }
                (false, false) => {
                    dark += 1;
                    "dark_spot"
                }
            };
            let (mean, max) = blob
                .intensity
                .as_ref()
                .map(|i| (i.mean, i.max))
                .unwrap_or((0.0, 0.0));
            defects.push(Value::structure(
                DEFECT,
                vec![
                    f("kind", Value::String(kind.into())),
                    f(
                        "polarity",
                        Value::enumeration(
                            DEVIATION,
                            VariantId::from_static(if brighter { "brighter" } else { "darker" }),
                        ),
                    ),
                    f("region", blob_value(blob, image.frame())?),
                    f("contrast", Value::Float(mean)),
                    f("peak", Value::Float(max)),
                ],
            ));
        }
        for (k, &l) in labels.values.iter().enumerate() {
            if l > 0 && keep[l as usize] {
                keep_mask[k] = 255;
            }
        }
    }
    let mask = Image::from_vec(w, h, PixelFormat::Gray8, keep_mask)
        .map_err(image_error)?
        .derived_from(image);
    let statistics = Value::structure(
        SURFACE_STATISTICS,
        vec![
            f("inspected_pixels", Value::Int(inspected as i64)),
            f("defect_pixels", Value::Int(defect_pixels as i64)),
            f(
                "defect_ratio",
                Value::Float(if inspected == 0 {
                    0.0
                } else {
                    defect_pixels as f64 / inspected as f64
                }),
            ),
            f("bright_spots", Value::Int(bright)),
            f("dark_spots", Value::Int(dark)),
            f("scratches", Value::Int(scratches)),
            f("mean_deviation", Value::Float(mean_deviation)),
        ],
    );
    Ok(SurfaceFound {
        contrast,
        mask,
        defects,
        statistics,
    })
}

fn defect_overlay(value: &Value) -> Result<Overlay, String> {
    crate::segmentation::blob_overlay(field(value, "region").map_err(|e| e.message)?)
}

fn register_surface(r: &mut Registrar) {
    r.register_type(TypeDefinition::structure(
        DEFECT,
        "Defect",
        "A defect candidate found by an inspection tool: its kind (an open vocabulary: \
         `bright_spot`, `dark_spot`, `scratch` from Inspect Surface; other tools and \
         models add their own), whether it is brighter or darker than its surroundings, its \
         region and its contrast. A candidate, not a verdict.",
        vec![
            def(
                "kind",
                "Kind",
                core_types::STRING,
                "What the tool took it for.",
            ),
            def(
                "polarity",
                "Polarity",
                DEVIATION,
                "Brighter or darker than expected.",
            ),
            def(
                "region",
                "Region",
                BLOB,
                "Its pixels, outline and shape measures.",
            ),
            def(
                "contrast",
                "Contrast",
                core_types::FLOAT,
                "Mean |deviation| over its pixels, gray levels.",
            ),
            def("peak", "Peak", core_types::FLOAT, "Largest |deviation|."),
        ],
    ));
    r.register_overlay(OverlayDefinition::new(DEFECT, defect_overlay));
    let int = |id, name, description| def(id, name, core_types::INT, description);
    let float = |id, name, description| def(id, name, core_types::FLOAT, description);
    r.register_type(TypeDefinition::structure(
        SURFACE_STATISTICS,
        "Surface Statistics",
        "What a surface inspection found, over the inspected pixels.",
        vec![
            int(
                "inspected_pixels",
                "Inspected Pixels",
                "Pixels the care mask selects.",
            ),
            int(
                "defect_pixels",
                "Defect Pixels",
                "Pixels of the defects kept.",
            ),
            float(
                "defect_ratio",
                "Defect Ratio",
                "Defect pixels over inspected pixels: contamination, 0 to 1.",
            ),
            int("bright_spots", "Bright Spots", "Compact brighter defects."),
            int("dark_spots", "Dark Spots", "Compact darker defects."),
            int(
                "scratches",
                "Scratches",
                "Elongated defects, either polarity.",
            ),
            float(
                "mean_deviation",
                "Mean Deviation",
                "Mean |deviation| from the local background: texture or noise level.",
            ),
        ],
    ));
    let node = NodeDefinition::new(
        NodeTypeId::from_static("std.inspect.surface"),
        "Inspect Surface",
    )
    .with_description(
        "Finds defects on a uniform surface without a reference image. Every \
        inspected pixel is compared with the mean of the inspected pixels in a \
        window around it (Background Size); connected pixels brighter or \
        darker by more than Tolerance, covering at least Minimum Area, are \
        defects. Elongated defects (Scratch Elongation, Scratch Length) are \
        classified as scratches, the others as bright or dark spots. Returns \
        the defects, their mask, the contrast image and statistics, including \
        the share of defective area. It gives no verdict. Codes: \
        `unsupported-format`, `size-mismatch`, `value-out-of-range`.",
    )
    .with_category(CATEGORY)
    .with_input(input("image", "Image", core_types::IMAGE))
    .with_input(
        input(
            "care",
            "Care Mask",
            Type::optional(core_types::IMAGE.into()),
        )
        .with_default(Literal::Null)
        .with_description("gray8, the image's size: non-zero pixels are inspected."),
    )
    .with_input(
        input("background_size", "Background Size", core_types::INT)
            .with_default(Literal::Int(31))
            .with_range(Some(3.0), Some(1001.0))
            .with_description(
                "Odd window (pixels) the local background is averaged over; larger than \
                     the defects.",
            ),
    )
    .with_input(
        input("tolerance", "Tolerance", core_types::FLOAT)
            .with_default(Literal::Float(25.0))
            .with_range(Some(0.0), Some(255.0))
            .with_description("Gray levels from the background that make a defect pixel."),
    )
    .with_input(
        input("min_area", "Minimum Area", core_types::INT)
            .with_default(Literal::Int(5))
            .with_range(Some(1.0), None)
            .with_description("Smaller regions (pixels) are left out as noise."),
    )
    .with_input(
        input(
            "scratch_elongation",
            "Scratch Elongation",
            core_types::FLOAT,
        )
        .with_default(Literal::Float(4.0))
        .with_range(Some(1.0), None)
        .with_description("Least length-to-width ratio of a scratch.")
        .advanced(),
    )
    .with_input(
        input("scratch_length", "Scratch Length", core_types::FLOAT)
            .with_default(Literal::Float(15.0))
            .with_range(Some(0.0), None)
            .with_description("Least length of a scratch, frame units.")
            .advanced(),
    )
    .with_output(output("defects", "Defects", Type::list(DEFECT.into())))
    .with_output(output("mask", "Defect Mask", core_types::IMAGE))
    .with_output(output("contrast", "Contrast", core_types::IMAGE))
    .with_output(output("statistics", "Statistics", SURFACE_STATISTICS));
    r.register_node(node, stateless(surface));
}

// ---------------------------------------------------------------- presence

/// One expected component: its measure over the region's pixels.
struct Presence {
    /// The region in the image's frame.
    region: Value,
    value: Option<f64>,
    /// Pixels of the region inside the image over pixels it covers.
    coverage: f64,
    state: &'static str,
}

/// Measures a rotated rectangle (in its own frame, placed through the
/// fixture) over the image's pixel centres inside it.
#[allow(clippy::too_many_arguments)]
fn presence_of(
    image: &Image,
    fixture: Option<&Fixture>,
    region: &Value,
    foreground: Option<f64>,
    range: (f64, f64),
    min_coverage: f64,
) -> Result<Presence, NodeError> {
    let center = field(region, "center")?;
    let frame = text(field(center, "frame")?)?;
    let mut c = as_p(center)?;
    let (mut w, mut h) = (
        number(field(region, "width")?)?,
        number(field(region, "height")?)?,
    );
    let mut theta = field(region, "angle")?
        .as_quantity()
        .map(|a| a.base_value())
        .ok_or_else(|| NodeError::internal("no angle"))?;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err(
            NodeError::invalid_input("a region needs a positive width and height")
                .with_code("invalid-region"),
        );
    }
    match fixture {
        Some(fixture) => {
            let pose = fixture.pose_for(image)?;
            if pose.from != frame {
                return Err(NodeError::invalid_input(format!(
                    "the region is in frame `{frame}` but the fixture places `{}`",
                    pose.from
                ))
                .with_code("frame-mismatch"));
            }
            c = pose.point(c);
            theta += pose.theta;
            w *= pose.scale;
            h *= pose.scale;
        }
        None if frame == image.frame() => {}
        None => {
            return Err(NodeError::invalid_input(format!(
                "the region is in frame `{frame}` but the image is in `{}`; give the \
                 fixture that places it",
                image.frame()
            ))
            .with_code("frame-mismatch"));
        }
    }
    // Image frame → pixels; the image's pixels as squares of side `pixel`.
    let spatial = &image.spatial().to_frame;
    let to_pixels = spatial.inverse().ok_or_else(|| {
        NodeError::invalid_input("the image's pixel mapping cannot be inverted")
            .with_code("pixel-mapping-unsupported")
    })?;
    let pixel_area = spatial.determinant().abs();
    let (sin, cos) = theta.sin_cos();
    let corners: Vec<(f64, f64)> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|(a, b)| {
            let (dx, dy) = (a * w / 2.0, b * h / 2.0);
            to_pixels.apply(c.x + dx * cos - dy * sin, c.y + dx * sin + dy * cos)
        })
        .collect();
    let (x0, x1) = corners
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p.0), b.max(p.0))
        });
    let (y0, y1) = corners
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p.1), b.max(p.1))
        });
    let (iw, ih) = (f64::from(image.width()), f64::from(image.height()));
    let (mut n, mut sum) = (0u64, 0.0f64);
    let (sx0, sx1) = (x0.floor().max(0.0), x1.ceil().min(iw));
    let (sy0, sy1) = (y0.floor().max(0.0), y1.ceil().min(ih));
    let mut y = sy0;
    while y < sy1 {
        let row = image.row(y as usize);
        let mut x = sx0;
        while x < sx1 {
            let (fx, fy) = spatial.apply(x + 0.5, y + 0.5);
            let (dx, dy) = (fx - c.x, fy - c.y);
            let (u, v) = (dx * cos + dy * sin, -dx * sin + dy * cos);
            if u.abs() <= w / 2.0 && v.abs() <= h / 2.0 {
                let level = f64::from(row[x as usize]);
                sum += match foreground {
                    Some(t) => f64::from(u8::from(level > t)),
                    None => level,
                };
                n += 1;
            }
            x += 1.0;
        }
        y += 1.0;
    }
    let expected = (w * h / pixel_area).max(1.0);
    let coverage = (n as f64 / expected).min(1.0);
    let value = (n > 0).then_some(sum / n as f64);
    let state = match value {
        _ if coverage < min_coverage => "unknown",
        Some(v) if (range.0..=range.1).contains(&v) => "present",
        Some(_) => "absent",
        None => "unknown",
    };
    let region = Value::structure(
        ROTATED_RECTANGLE,
        vec![
            f(
                "center",
                crate::fitting::point_value(c.x, c.y, image.frame()),
            ),
            f("width", Value::Float(w)),
            f("height", Value::Float(h)),
            f("angle", crate::quantities::degrees_value(theta)),
        ],
    );
    Ok(Presence {
        region,
        value,
        coverage,
        state,
    })
}

fn presence(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    gray(&image, "the image")?;
    let fixture = read_fixture(ctx)?;
    let low: f64 = ctx.input("present_min")?;
    let high: f64 = ctx.input("present_max")?;
    let threshold: f64 = ctx.input("threshold")?;
    let min_coverage: f64 = ctx.input("min_coverage")?;
    if !(low.is_finite() && high.is_finite() && low <= high) {
        return Err(
            NodeError::invalid_input("Present Minimum is above Present Maximum")
                .with_code("invalid-range"),
        );
    }
    if !(0.0..=1.0).contains(&min_coverage) || !(0.0..=255.0).contains(&threshold) {
        return Err(NodeError::invalid_input(
            "Minimum Coverage must be 0 to 1 and Threshold 0 to 255",
        )
        .with_code("value-out-of-range"));
    }
    let foreground = match ctx.input_variant("measure")? {
        "foreground_ratio" => Some(threshold),
        _ => None,
    };
    let regions = ctx
        .input_value("regions")?
        .as_list()
        .ok_or_else(|| NodeError::internal("the regions are not a list"))?
        .items()
        .to_vec();
    let mut items = Vec::with_capacity(regions.len());
    let mut counts = [0i64; 3];
    for (i, region) in regions.iter().enumerate() {
        if ctx.cancellation().is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let p = presence_of(
            &image,
            fixture.as_ref(),
            region,
            foreground,
            (low, high),
            min_coverage,
        )?;
        counts[match p.state {
            "present" => 0,
            "absent" => 1,
            _ => 2,
        }] += 1;
        items.push(Value::structure(
            PRESENCE,
            vec![
                f("index", Value::Int(i as i64)),
                f(
                    "state",
                    Value::enumeration(PRESENCE_STATE, VariantId::from_static(p.state)),
                ),
                f(
                    "value",
                    match p.value {
                        Some(v) => Value::some(Value::Float(v)),
                        None => Value::none(core_types::FLOAT.into()),
                    },
                ),
                f("coverage", Value::Float(p.coverage)),
                f("region", p.region),
            ],
        ));
    }
    ctx.set_output("present", Value::Int(counts[0]))?;
    ctx.set_output("absent", Value::Int(counts[1]))?;
    ctx.set_output("unknown", Value::Int(counts[2]))?;
    ctx.set_output(
        "complete",
        Value::Bool(counts[1] == 0 && counts[2] == 0 && !regions.is_empty()),
    )?;
    ctx.set_output(
        "items",
        Value::list(PRESENCE.into(), items).map_err(|e| NodeError::internal(e.to_string()))?,
    )
}

fn presence_overlay(value: &Value) -> Result<Overlay, String> {
    let region = field(value, "region").map_err(|e| e.message)?;
    let err = |e: NodeError| e.message;
    let center = field(region, "center").map_err(err)?;
    let frame = text(field(center, "frame").map_err(err)?).map_err(err)?;
    let c = as_p(center).map_err(err)?;
    let (w, h) = (
        number(field(region, "width").map_err(err)?).map_err(err)?,
        number(field(region, "height").map_err(err)?).map_err(err)?,
    );
    let theta = field(region, "angle")
        .map_err(err)?
        .as_quantity()
        .map(|a| a.base_value())
        .ok_or("no angle")?;
    let (sin, cos) = theta.sin_cos();
    let points = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|(a, b)| {
            let (dx, dy) = (a * w / 2.0, b * h / 2.0);
            [c.x + dx * cos - dy * sin, c.y + dx * sin + dy * cos]
        })
        .collect();
    let mut overlay = Overlay::new(frame).with_shape(Shape::Polyline {
        points,
        closed: true,
    });
    // An absent component is crossed out.
    let absent = matches!(
        field(value, "state")
            .map_err(err)?
            .as_enum()
            .map(|e| e.variant().as_str()),
        Some("absent")
    );
    if absent {
        let (dx, dy) = (w / 2.0, h / 2.0);
        for (a, b) in [((-1.0, -1.0), (1.0, 1.0)), ((1.0, -1.0), (-1.0, 1.0))] {
            let at = |(s, t): (f64, f64)| {
                let (x, y) = (s * dx, t * dy);
                [c.x + x * cos - y * sin, c.y + x * sin + y * cos]
            };
            overlay = overlay.with_shape(Shape::Polyline {
                points: vec![at(a), at(b)],
                closed: false,
            });
        }
    }
    Ok(overlay)
}

fn register_presence(r: &mut Registrar) {
    r.register_type(TypeDefinition::enumeration(
        PRESENCE_STATE,
        "Presence",
        "Whether an expected component is there.",
        vec![
            variant(
                "present",
                "Present",
                "Its measure lies within Present Minimum..Maximum.",
            ),
            variant("absent", "Absent", "Its measure lies outside the range."),
            variant(
                "unknown",
                "Unknown",
                "Too little of its region lies on the image to tell (Minimum Coverage).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        PRESENCE_MEASURE,
        "Presence Measure",
        "What is measured over a component's region.",
        vec![
            variant(
                "mean_intensity",
                "Mean Intensity",
                "The mean gray level of its pixels.",
            ),
            variant(
                "foreground_ratio",
                "Foreground Ratio",
                "The share of its pixels above Threshold, 0 to 1.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::structure(
        PRESENCE,
        "Presence Check",
        "One expected component of an assembly: its state, the measure and the region in \
         the image's frame.",
        vec![
            def("index", "Index", core_types::INT, "Its place in Regions."),
            def(
                "state",
                "State",
                PRESENCE_STATE,
                "Present, absent or unknown.",
            ),
            def(
                "value",
                "Value",
                Type::optional(core_types::FLOAT.into()),
                "The measure; absent when no pixel of the region is on the image.",
            ),
            def(
                "coverage",
                "Coverage",
                core_types::FLOAT,
                "Pixels of the region on the image over the pixels it covers, 0 to 1.",
            ),
            def(
                "region",
                "Region",
                ROTATED_RECTANGLE,
                "In the image's frame.",
            ),
        ],
    ));
    r.register_overlay(OverlayDefinition::new(PRESENCE, presence_overlay));
    let node = NodeDefinition::new(
        NodeTypeId::from_static("std.inspect.presence"),
        "Check Presence",
    )
    .with_description(
        "Checks whether the components of an assembly are present. For every \
        expected region, in the image's frame or a fixture's, it measures the \
        mean gray value or the foreground ratio and reports present (within \
        the range), absent, or unknown (too little of the region lies on the \
        image). Returns the counts and Complete, which is true when every \
        component is present. Codes: `unsupported-format`, `invalid-region`, \
        `invalid-range`, `frame-mismatch`, `stale-fixture`, \
        `value-out-of-range`.",
    )
    .with_category(CATEGORY)
    .with_input(input("image", "Image", core_types::IMAGE))
    .with_input(
        input("regions", "Regions", Type::list(ROTATED_RECTANGLE.into()))
            .with_description("Where each component is expected."),
    )
    .with_input(
        input("fixture", "Fixture", Type::optional(FIXTURE.into()))
            .with_default(Literal::Null)
            .with_description("Places regions given in the fixture's frame."),
    )
    .with_input(enum_in(
        "measure",
        "Measure",
        PRESENCE_MEASURE,
        "mean_intensity",
    ))
    .with_input(
        input("threshold", "Threshold", core_types::FLOAT)
            .with_default(Literal::Float(128.0))
            .with_range(Some(0.0), Some(255.0))
            .with_description("Gray level above which a pixel is foreground (Foreground Ratio)."),
    )
    .with_input(
        input("present_min", "Present Minimum", core_types::FLOAT)
            .with_default(Literal::Float(128.0))
            .with_description("Least measure of a present component."),
    )
    .with_input(
        input("present_max", "Present Maximum", core_types::FLOAT)
            .with_default(Literal::Float(255.0))
            .with_description("Largest measure of a present component."),
    )
    .with_input(
        input("min_coverage", "Minimum Coverage", core_types::FLOAT)
            .with_default(Literal::Float(0.9))
            .with_range(Some(0.0), Some(1.0))
            .with_description("Least share of a region on the image to decide.")
            .advanced(),
    )
    .with_output(output("items", "Components", Type::list(PRESENCE.into())))
    .with_output(output("present", "Present", core_types::INT))
    .with_output(output("absent", "Absent", core_types::INT))
    .with_output(output("unknown", "Unknown", core_types::INT))
    .with_output(output("complete", "Complete", core_types::BOOL));
    r.register_node(node, stateless(presence));
}

// ------------------------------------------------------------------ widths

/// Where one caliper of a width tool stands, in the path's frame.
struct Station {
    at: P,
    /// The search direction (across the path), radians.
    normal: f64,
}

/// What one caliper measured, in the image's frame.
struct Sample {
    position: P,
    direction: P,
    state: &'static str,
    pair: Option<(P, P, f64)>,
    region: Value,
}

impl Sample {
    /// The pair's centre from the station, along the search direction.
    fn offset(&self) -> Option<f64> {
        self.pair.map(|(a, b, _)| {
            let (mx, my) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            (mx - self.position.x) * self.direction.x + (my - self.position.y) * self.direction.y
        })
    }
}

struct Tolerance {
    lower: f64,
    upper: f64,
    max_offset: f64,
}

impl Tolerance {
    fn read(ctx: &ExecContext<'_>) -> Result<Tolerance, NodeError> {
        let lower: f64 = ctx.input("lower")?;
        let upper: f64 = ctx.input("upper")?;
        let max_offset: f64 = ctx.input("max_offset")?;
        if !(lower.is_finite() && upper.is_finite() && lower <= upper && max_offset >= 0.0) {
            return Err(NodeError::invalid_input(
                "the tolerance needs Lower ≤ Upper and a Maximum Offset of at least 0",
            )
            .with_code("invalid-range"));
        }
        Ok(Tolerance {
            lower,
            upper,
            max_offset,
        })
    }

    fn within(&self, sample: &Sample) -> bool {
        match (sample.pair, sample.offset()) {
            (Some((_, _, w)), Some(offset)) => {
                (self.lower..=self.upper).contains(&w) && offset.abs() <= self.max_offset
            }
            _ => false,
        }
    }
}

fn samples_input(ctx: &ExecContext<'_>) -> Result<usize, NodeError> {
    let n: i64 = ctx.input("samples")?;
    if !(1..=MAX_SAMPLES).contains(&n) {
        return Err(NodeError::invalid_input(format!(
            "Samples is {n}, outside 1 to {MAX_SAMPLES}"
        ))
        .with_code("value-out-of-range"));
    }
    Ok(n as usize)
}

fn length_input(ctx: &ExecContext<'_>, port: &str) -> Result<f64, NodeError> {
    let v: f64 = ctx.input(port)?;
    if !(v.is_finite() && (0.0..=1e6).contains(&v)) {
        return Err(
            NodeError::invalid_input(format!("`{port}` is {v}, not a length"))
                .with_code("value-out-of-range"),
        );
    }
    Ok(v)
}

/// Runs a caliper at every station.
#[allow(clippy::too_many_arguments)]
fn measure_along(
    ctx: &ExecContext<'_>,
    image: &Image,
    fixture: Option<&Fixture>,
    frame: &str,
    stations: &[Station],
    search: f64,
    width: f64,
    set: &PairSettings,
) -> Result<Vec<Sample>, NodeError> {
    let mut out = Vec::with_capacity(stations.len());
    for station in stations {
        if ctx.cancellation().is_cancelled() {
            return Err(NodeError::cancelled());
        }
        // The caliper's search line is centred on the station.
        let probe = probe_pair(
            image,
            fixture,
            frame,
            station.at,
            search,
            width,
            station.normal,
            set,
        )?;
        let center = field(&probe.region, "center")?;
        let angle = field(&probe.region, "angle")?
            .as_quantity()
            .map(|a| a.base_value())
            .ok_or_else(|| NodeError::internal("no angle"))?;
        out.push(Sample {
            position: as_p(center)?,
            direction: P {
                x: angle.cos(),
                y: angle.sin(),
            },
            state: probe.state,
            pair: probe.pair,
            region: probe.region,
        });
    }
    Ok(out)
}

fn sample_value(index: usize, s: &Sample, tolerance: &Tolerance, frame: &str) -> Value {
    let point = |p: P| crate::fitting::point_value(p.x, p.y, frame);
    let opt_point = |p: Option<P>| match p {
        Some(p) => Value::some(point(p)),
        None => Value::none(POINT.into()),
    };
    let opt_float = |v: Option<f64>| match v {
        Some(v) => Value::some(Value::Float(v)),
        None => Value::none(core_types::FLOAT.into()),
    };
    Value::structure(
        WIDTH_SAMPLE,
        vec![
            f("index", Value::Int(index as i64)),
            f("position", point(s.position)),
            f(
                "status",
                Value::enumeration(CALIPER_STATUS, VariantId::from_static(s.state)),
            ),
            f("width", opt_float(s.pair.map(|p| p.2))),
            f("offset", opt_float(s.offset())),
            f("first", opt_point(s.pair.map(|p| p.0))),
            f("second", opt_point(s.pair.map(|p| p.1))),
            f("within", Value::Bool(tolerance.within(s))),
        ],
    )
}

/// The outputs every width tool has; returns the samples' validity.
fn set_width_outputs(
    ctx: &mut ExecContext<'_>,
    samples: Vec<Sample>,
    tolerance: &Tolerance,
    frame: &str,
) -> Result<Vec<bool>, NodeError> {
    let list = |ty: TypeId, items: Vec<Value>| {
        Value::list(ty.into(), items).map_err(|e| NodeError::internal(e.to_string()))
    };
    let widths: Vec<f64> = samples.iter().filter_map(|s| s.pair.map(|p| p.2)).collect();
    let offsets: Vec<f64> = samples.iter().filter_map(Sample::offset).collect();
    let n = samples.len();
    let valid = widths.len();
    let statistics = if valid == 0 {
        Value::none(WIDTH_STATISTICS.into())
    } else {
        let mean = widths.iter().sum::<f64>() / valid as f64;
        let variance = widths.iter().map(|w| (w - mean).powi(2)).sum::<f64>() / valid as f64;
        let min = widths.iter().copied().fold(f64::INFINITY, f64::min);
        let max = widths.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let out_of_tolerance = samples
            .iter()
            .filter(|s| s.pair.is_some() && !tolerance.within(s))
            .count();
        let max_offset = offsets.iter().fold(0.0f64, |m, o| m.max(o.abs()));
        Value::some(Value::structure(
            WIDTH_STATISTICS,
            vec![
                f("samples", Value::Int(n as i64)),
                f("valid", Value::Int(valid as i64)),
                f("invalid", Value::Int((n - valid) as i64)),
                f("coverage", Value::Float(valid as f64 / n as f64)),
                f("mean", Value::Float(mean)),
                f("min", Value::Float(min)),
                f("max", Value::Float(max)),
                f("stddev", Value::Float(variance.sqrt())),
                f("out_of_tolerance", Value::Int(out_of_tolerance as i64)),
                f("max_offset", Value::Float(max_offset)),
            ],
        ))
    };
    let validity: Vec<bool> = samples.iter().map(|s| s.pair.is_some()).collect();
    let all_within = valid == n && samples.iter().all(|s| tolerance.within(s));
    ctx.set_output(
        "samples",
        list(
            WIDTH_SAMPLE,
            samples
                .iter()
                .enumerate()
                .map(|(i, s)| sample_value(i, s, tolerance, frame))
                .collect(),
        )?,
    )?;
    ctx.set_output("widths", Value::floats(widths))?;
    ctx.set_output("statistics", statistics)?;
    ctx.set_output("all_within", Value::Bool(all_within))?;
    ctx.set_output(
        "calipers",
        list(
            ROTATED_RECTANGLE,
            samples.into_iter().map(|s| s.region).collect(),
        )?,
    )?;
    Ok(validity)
}

fn read_fixture(ctx: &ExecContext<'_>) -> Result<Option<Fixture>, NodeError> {
    match optional(ctx.input_value("fixture")?) {
        Some(v) => Ok(Some(Fixture::read(v).map_err(NodeError::internal)?)),
        None => Ok(None),
    }
}

/// Gaps (or widths) at evenly spaced calipers across a rotated rectangle.
fn gaps(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let fixture = read_fixture(ctx)?;
    let set = PairSettings::read(ctx)?;
    let tolerance = Tolerance::read(ctx)?;
    let region = ctx.input_value("region")?.clone();
    let center = field(&region, "center")?;
    let frame = text(field(center, "frame")?)?;
    let c = as_p(center)?;
    let extent = number(field(&region, "width")?)?;
    let search = number(field(&region, "height")?)?;
    let theta = field(&region, "angle")?
        .as_quantity()
        .map(|a| a.base_value())
        .ok_or_else(|| NodeError::internal("no angle"))?;
    if !(extent.is_finite() && search.is_finite() && extent > 0.0 && search > 0.0) {
        return Err(NodeError::invalid_input(
            "the region needs a positive width (along the gap) and height (across it)",
        )
        .with_code("invalid-region"));
    }
    let n = samples_input(ctx)?;
    let width = match length_input(ctx, "caliper_width")? {
        0.0 => extent / n as f64,
        w => w,
    };
    let u = P {
        x: theta.cos(),
        y: theta.sin(),
    };
    let stations: Vec<Station> = (0..n)
        .map(|i| Station {
            at: c.add(u.scale(extent * ((i as f64 + 0.5) / n as f64 - 0.5))),
            normal: theta + std::f64::consts::FRAC_PI_2,
        })
        .collect();
    let samples = measure_along(
        ctx,
        &image,
        fixture.as_ref(),
        &frame,
        &stations,
        search,
        width,
        &set,
    )?;
    set_width_outputs(ctx, samples, &tolerance, image.frame())?;
    Ok(())
}

/// Stations evenly spaced by arc length along a polyline, with the spacing.
fn stations_along(points: &[P], closed: bool, n: usize) -> Option<(Vec<Station>, f64)> {
    let mut path = points.to_vec();
    if closed && points.len() > 2 {
        path.push(points[0]);
    }
    let lengths: Vec<f64> = path
        .windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .collect();
    let total: f64 = lengths.iter().sum();
    if path.len() < 2 || total.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let spacing = total / n as f64;
    let mut out = Vec::with_capacity(n);
    let (mut segment, mut before) = (0usize, 0.0);
    for i in 0..n {
        // Open paths: stations at the middle of n equal parts; closed: the
        // same, around the loop.
        let s = spacing * (i as f64 + 0.5);
        while segment + 1 < lengths.len() && before + lengths[segment] < s {
            before += lengths[segment];
            segment += 1;
        }
        let (a, b) = (path[segment], path[segment + 1]);
        let t = if lengths[segment] > 0.0 {
            ((s - before) / lengths[segment]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tangent = (b.y - a.y).atan2(b.x - a.x);
        out.push(Station {
            at: P {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
            },
            normal: tangent + std::f64::consts::FRAC_PI_2,
        });
    }
    Some((out, spacing))
}

/// A bead (glue, sealant, weld) along a path: its width and displacement at
/// evenly spaced calipers, and where it is missing.
fn bead(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let fixture = read_fixture(ctx)?;
    let set = PairSettings::read(ctx)?;
    let tolerance = Tolerance::read(ctx)?;
    let path = ctx.input_value("path")?.clone();
    let vertices = field(&path, "vertices")?
        .as_list()
        .ok_or_else(|| NodeError::internal("the path has no vertices"))?;
    let frame = match vertices.items().first() {
        Some(v) => text(field(v, "frame")?)?,
        None => crate::geometry::DEFAULT_FRAME.to_owned(),
    };
    let points = crate::geometry::list_xy(vertices)?;
    let closed: bool = ctx.input("closed")?;
    let n = samples_input(ctx)?;
    let Some((stations, spacing)) = stations_along(&points, closed, n) else {
        return Err(
            NodeError::invalid_input("the path needs at least two distinct vertices")
                .with_code("invalid-region"),
        );
    };
    let search = length_input(ctx, "search_length")?;
    if search == 0.0 {
        return Err(NodeError::invalid_input("Search Length must be positive")
            .with_code("value-out-of-range"));
    }
    let width = match length_input(ctx, "caliper_width")? {
        0.0 => spacing,
        w => w,
    };
    let samples = measure_along(
        ctx,
        &image,
        fixture.as_ref(),
        &frame,
        &stations,
        search,
        width,
        &set,
    )?;
    // The path's spacing in the image's frame (a fixture may scale).
    let scale = match samples.as_slice() {
        [a, b, ..] if !closed || samples.len() > 2 => {
            (b.position.x - a.position.x).hypot(b.position.y - a.position.y) / spacing
        }
        _ => 1.0,
    };
    let validity = set_width_outputs(ctx, samples, &tolerance, image.frame())?;
    // Missing segments: runs of samples without a bead; a closed path's
    // run may wrap around.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < validity.len() {
        if validity[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < validity.len() && !validity[i] {
            i += 1;
        }
        runs.push((start, i - 1));
    }
    if closed && runs.len() > 1 {
        let last = runs[runs.len() - 1];
        if runs[0].0 == 0 && last.1 == validity.len() - 1 {
            runs[0].0 = last.0;
            runs.pop();
        }
    }
    let count = |(a, b): (usize, usize)| {
        if b >= a {
            b - a + 1
        } else {
            validity.len() - a + b + 1
        }
    };
    let step = spacing * scale;
    let segments: Vec<Value> = runs
        .iter()
        .map(|&run| {
            Value::structure(
                PATH_SEGMENT,
                vec![
                    f("first", Value::Int(run.0 as i64)),
                    f("last", Value::Int(run.1 as i64)),
                    f("samples", Value::Int(count(run) as i64)),
                    f("length", Value::Float(count(run) as f64 * step)),
                ],
            )
        })
        .collect();
    let longest = runs.iter().map(|&r| count(r)).max().unwrap_or(0) as f64 * step;
    ctx.set_output("continuous", Value::Bool(runs.is_empty()))?;
    ctx.set_output("longest_missing", Value::Float(longest))?;
    ctx.set_output(
        "missing",
        Value::list(PATH_SEGMENT.into(), segments)
            .map_err(|e| NodeError::internal(e.to_string()))?,
    )
}

/// A width sample: the pair as a line between its edges, the station as a
/// point; a sample without a pair only its station.
fn sample_overlay(value: &Value) -> Result<Overlay, String> {
    let err = |e: NodeError| e.message;
    let position = field(value, "position").map_err(err)?;
    let frame = text(field(position, "frame").map_err(err)?).map_err(err)?;
    let at = as_p(position).map_err(err)?;
    let mut overlay = Overlay::new(frame).with_shape(Shape::Point { x: at.x, y: at.y });
    if let (Some(a), Some(b)) = (
        optional(field(value, "first").map_err(err)?),
        optional(field(value, "second").map_err(err)?),
    ) {
        let (a, b) = (as_p(a).map_err(err)?, as_p(b).map_err(err)?);
        overlay = overlay.with_shape(Shape::Polyline {
            points: vec![[a.x, a.y], [b.x, b.y]],
            closed: false,
        });
    }
    Ok(overlay)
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
        "Compares a gray8 image with a reference image of a good part, \
        pixel by pixel. The reference is placed in the same frame or through \
        an alignment such as the pose of a pattern match, and sampled \
        bilinearly. Returns the absolute difference image, the defect mask \
        (differences beyond Tolerance in regions of at least Minimum Area), \
        the defect regions as blobs with their difference statistics, and \
        comparison statistics. It gives no verdict: decide on the statistics \
        or the regions. Without the alignment it requires, or with too little \
        overlap, nothing is compared, and Status says why. Codes: \
        `unsupported-format`, `size-mismatch`, `frame-mismatch`, \
        `invalid-transform`, `pixel-mapping-unsupported`, \
        `value-out-of-range`.",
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
            .with_range(Some(0.0), Some(255.0))
            .with_description("A deviation beyond this many gray levels is a defect pixel."),
    )
    .with_input(enum_in("polarity", "Deviation", DEVIATION, "either"))
    .with_input(
        input("min_area", "Minimum Area", core_types::INT)
            .with_default(Literal::Int(5))
            .with_range(Some(1.0), None)
            .with_description("Smaller defect regions (pixels) are left out as noise."),
    )
    .with_input(enum_in("brightness", "Brightness", BRIGHTNESS, "absolute").advanced())
    .with_input(
        input("min_coverage", "Minimum Coverage", core_types::FLOAT)
            .with_default(Literal::Float(0.9))
            .with_range(Some(0.0), Some(1.0))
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
    register_widths(r);
    register_surface(r);
    register_presence(r);
    Ok(())
}

fn register_widths(r: &mut Registrar) {
    let float = |id, name, description| def(id, name, core_types::FLOAT, description);
    let int = |id, name, description| def(id, name, core_types::INT, description);
    r.register_type(TypeDefinition::structure(
        WIDTH_SAMPLE,
        "Width Sample",
        "What one caliper of a width tool (gaps, beads) measured, in the image's frame. \
         Width and offset are absent when the caliper found no pair: an invalid sample, \
         never a width of 0.",
        vec![
            int(
                "index",
                "Index",
                "The caliper's place along the path, from 0.",
            ),
            def(
                "position",
                "Position",
                POINT,
                "The station: the caliper's centre.",
            ),
            def(
                "status",
                "Status",
                CALIPER_STATUS,
                "`found`, or why the caliper has no pair.",
            ),
            def(
                "width",
                "Width",
                Type::optional(core_types::FLOAT.into()),
                "From the first edge to the second, frame units.",
            ),
            def(
                "offset",
                "Offset",
                Type::optional(core_types::FLOAT.into()),
                "The pair's centre from the station along the search direction (signed).",
            ),
            def(
                "first",
                "First Edge",
                Type::optional(POINT.into()),
                "The first edge.",
            ),
            def(
                "second",
                "Second Edge",
                Type::optional(POINT.into()),
                "The second edge.",
            ),
            def(
                "within",
                "Within Tolerance",
                core_types::BOOL,
                "A pair whose width is within Lower..Upper and whose offset within Maximum \
                 Offset. False for an invalid sample.",
            ),
        ],
    ));
    r.register_overlay(OverlayDefinition::new(WIDTH_SAMPLE, sample_overlay));
    r.register_type(TypeDefinition::structure(
        WIDTH_STATISTICS,
        "Width Statistics",
        "Statistics of a width tool over its valid samples.",
        vec![
            int("samples", "Samples", "Calipers placed."),
            int("valid", "Valid", "Calipers that found a pair."),
            int("invalid", "Invalid", "Calipers without a pair."),
            float("coverage", "Coverage", "Valid over placed, 0 to 1."),
            float("mean", "Mean", "Mean width, frame units."),
            float("min", "Minimum", "Smallest width."),
            float("max", "Maximum", "Largest width."),
            float(
                "stddev",
                "Standard Deviation",
                "Of the widths (population).",
            ),
            int(
                "out_of_tolerance",
                "Out of Tolerance",
                "Valid samples outside Lower..Upper or Maximum Offset.",
            ),
            float(
                "max_offset",
                "Maximum Offset",
                "Largest |offset| of a valid sample.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::structure(
        PATH_SEGMENT,
        "Path Segment",
        "A run of consecutive samples along a path (a missing stretch of a bead).",
        vec![
            int("first", "First", "Index of its first sample."),
            int(
                "last",
                "Last",
                "Index of its last sample (below First when it wraps around a closed path).",
            ),
            int("samples", "Samples", "How many samples."),
            float(
                "length",
                "Length",
                "Samples × spacing, in the image's frame units.",
            ),
        ],
    ));
    let common = |node: NodeDefinition| {
        node.with_category(CATEGORY)
            .with_input(input("image", "Image", core_types::IMAGE))
    };
    let tail = |node: NodeDefinition| {
        pair_probe_inputs(
            node.with_input(
                input("fixture", "Fixture", Type::optional(FIXTURE.into()))
                    .with_default(Literal::Null)
                    .with_description("Places a path or region given in the fixture's frame."),
            )
            .with_input(
                input("samples", "Samples", core_types::INT)
                    .with_default(Literal::Int(20))
                    .with_description("Calipers, evenly spaced."),
            )
            .with_input(
                input("caliper_width", "Caliper Width", core_types::FLOAT)
                    .with_default(Literal::Float(0.0))
                    .with_description("Projection width of each caliper; 0: the spacing.")
                    .advanced(),
            ),
        )
        .with_input(
            input("lower", "Lower", core_types::FLOAT)
                .with_default(Literal::Float(0.0))
                .with_description("Least acceptable width (tolerance, frame units)."),
        )
        .with_input(
            input("upper", "Upper", core_types::FLOAT)
                .with_default(Literal::Float(1e6))
                .with_description("Largest acceptable width."),
        )
        .with_input(
            input("max_offset", "Maximum Offset", core_types::FLOAT)
                .with_default(Literal::Float(1e6))
                .with_description("Largest acceptable |offset| of a pair from its station."),
        )
        .with_output(output(
            "samples",
            "Samples",
            Type::list(WIDTH_SAMPLE.into()),
        ))
        .with_output(output(
            "widths",
            "Widths",
            Type::list(core_types::FLOAT.into()),
        ))
        .with_output(output(
            "statistics",
            "Statistics",
            Type::optional(WIDTH_STATISTICS.into()),
        ))
        .with_output(output("all_within", "All Within", core_types::BOOL))
        .with_output(output(
            "calipers",
            "Calipers",
            Type::list(ROTATED_RECTANGLE.into()),
        ))
    };
    let gaps_node = common(
        NodeDefinition::new(NodeTypeId::from_static("std.inspect.gaps"), "Measure Gaps")
            .with_description(
                "Measures a gap or a width at evenly spaced positions along a \
                rotated rectangle: at each position a caliper searches across \
                the rectangle (along its height) for an edge pair. Every \
                position is a sample with its width and offset, or invalid \
                with its status; the node also returns the widths, statistics \
                with the coverage of valid samples, and whether all are within \
                the tolerance. In the image's frame or the fixture's. Codes: \
                `invalid-region`, `invalid-range`, `value-out-of-range`, \
                `unsupported-format`, `frame-mismatch`.",
            ),
    )
    .with_input(
        input("region", "Region", ROTATED_RECTANGLE)
            .with_description("Calipers stand along its width; each searches across its height."),
    );
    r.register_node(tail(gaps_node), stateless(gaps));
    let bead_node = common(
        NodeDefinition::new(NodeTypeId::from_static("std.inspect.bead"), "Inspect Bead")
            .with_description(
                "Inspects a bead of adhesive, sealant or weld along a path. \
                Calipers placed across the path at evenly spaced stations \
                measure its width and the displacement of its centre (offset). \
                Returns every sample (invalid ones with their status), \
                statistics, the samples whose width or offset is out of \
                tolerance, the missing segments (consecutive stations without \
                a bead, continuing across the start of a closed path), the \
                longest of them, and the continuity. Codes: `invalid-region`, \
                `invalid-range`, `value-out-of-range`, `unsupported-format`, \
                `frame-mismatch`.",
            ),
    )
    .with_input(
        input("path", "Path", POLYGON)
            .with_description("The bead's expected centre line, in its vertices' frame."),
    )
    .with_input(
        input("closed", "Closed", core_types::BOOL)
            .with_default(Literal::Bool(false))
            .with_description("Whether the path returns to its first vertex."),
    )
    .with_input(
        input("search_length", "Search Length", core_types::FLOAT)
            .with_default(Literal::Float(20.0))
            .with_description("Length of each caliper, across the path."),
    );
    let bead_node = tail(bead_node)
        .with_output(output(
            "missing",
            "Missing Segments",
            Type::list(PATH_SEGMENT.into()),
        ))
        .with_output(output(
            "longest_missing",
            "Longest Missing",
            core_types::FLOAT,
        ))
        .with_output(output("continuous", "Continuous", core_types::BOOL));
    r.register_node(bead_node, stateless(bead));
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
        // The declared range includes its end: 255 is accepted, above it not.
        for (tolerance, accepted) in [(255.0, true), (255.5, false)] {
            for node in ["std.inspect.golden", "std.inspect.surface"] {
                let mut inputs = vec![
                    ("image", Value::Image(golden.clone())),
                    ("tolerance", Value::Float(tolerance)),
                ];
                if node == "std.inspect.golden" {
                    inputs.push(("reference", Value::Image(golden.clone())));
                }
                assert_eq!(
                    run_node(node, &inputs).is_ok(),
                    accepted,
                    "{node} {tolerance}"
                );
            }
        }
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

    // ------------------------------------------------------------ widths

    fn samples(o: &Outputs) -> Vec<Value> {
        out(o, "samples").as_list().unwrap().items().to_vec()
    }

    fn sample_width(v: &Value) -> Option<f64> {
        optional(v.as_struct().unwrap().field("width").unwrap()).map(|w| number(w).unwrap())
    }

    fn sample_status(v: &Value) -> String {
        v.as_struct()
            .unwrap()
            .field("status")
            .unwrap()
            .as_enum()
            .unwrap()
            .variant()
            .as_str()
            .to_owned()
    }

    fn width_stat(o: &Outputs, name: &str) -> f64 {
        match optional(out(o, "statistics"))
            .and_then(|s| s.as_struct())
            .and_then(|s| s.field(name))
        {
            Some(Value::Int(v)) => *v as f64,
            Some(Value::Float(v)) => *v,
            other => panic!("{name}: {other:?}"),
        }
    }

    fn rotated(cx: f64, cy: f64, w: f64, h: f64) -> Value {
        Value::structure(
            ROTATED_RECTANGLE,
            vec![
                f("center", crate::fitting::point_value(cx, cy, "image")),
                f("width", Value::Float(w)),
                f("height", Value::Float(h)),
                f("angle", crate::quantities::degrees_value(0.0)),
            ],
        )
    }

    /// A dark gap from y = 38 widening from 4 px at x = 0 to 8 px at
    /// x = 160 between bright plates, closed for 30 ≤ x < 46.
    #[test]
    fn gaps_are_measured_at_every_caliper_and_invalid_ones_are_shown() {
        let gap = |x: f64| 4.0 + 4.0 * x / 160.0;
        let image = render(160, 80, 200.0, 30.0, move |x, y| {
            !(30.0..46.0).contains(&x) && (38.0..38.0 + gap(x)).contains(&y)
        });
        let o = run_node(
            "std.inspect.gaps",
            &[
                ("image", Value::Image(image)),
                ("region", rotated(80.0, 40.0, 120.0, 24.0)),
                ("samples", Value::Int(12)),
                ("caliper_width", Value::Float(2.0)),
                (
                    "first",
                    variant_of(crate::caliper::TRANSITION, "light_to_dark"),
                ),
                (
                    "second",
                    variant_of(crate::caliper::TRANSITION, "dark_to_light"),
                ),
                ("lower", Value::Float(4.5)),
                ("upper", Value::Float(8.0)),
            ],
        )
        .unwrap();
        let all = samples(&o);
        assert_eq!(all.len(), 12);
        // Stations at x = 25, 35, …, 135; the one at 35 is closed.
        for (i, v) in all.iter().enumerate() {
            let x = 25.0 + 10.0 * i as f64;
            match sample_width(v) {
                Some(w) => assert!((w - gap(x)).abs() < 0.1, "x {x}: {w} against {}", gap(x)),
                None => {
                    assert_eq!(x, 35.0, "only the closed stretch is invalid");
                    assert_eq!(sample_status(v), "no_edge");
                }
            }
        }
        assert_eq!(width_stat(&o, "invalid"), 1.0);
        assert!((width_stat(&o, "coverage") - 11.0 / 12.0).abs() < 1e-9);
        // x = 25 gives 4.6, inside; nothing beyond 8: all valid ones within,
        // but not "all within" because one sample is invalid.
        assert_eq!(width_stat(&o, "out_of_tolerance"), 0.0);
        assert!(matches!(out(&o, "all_within"), Value::Bool(false)));
        assert_eq!(out(&o, "widths").as_list().unwrap().len(), 11);
        assert_eq!(out(&o, "calipers").as_list().unwrap().len(), 12);
    }

    /// The limits the tools check at run time are declared, so that editors
    /// and agents see them before a run.
    #[test]
    fn inspection_settings_declare_their_ranges() {
        let registry = crate::test_support::registry();
        let range = |node: &'static str, port: &str| {
            let definition = &registry
                .node(&ov_core::NodeTypeId::from_static(node))
                .unwrap()
                .definition;
            let input = definition
                .inputs
                .iter()
                .find(|i| i.id.as_str() == port)
                .unwrap();
            let r = input.range.unwrap();
            (r.min, r.max)
        };
        assert_eq!(
            range("std.inspect.golden", "tolerance"),
            (Some(0.0), Some(255.0))
        );
        assert_eq!(
            range("std.inspect.golden", "min_coverage"),
            (Some(0.0), Some(1.0))
        );
        assert_eq!(
            range("std.inspect.surface", "background_size"),
            (Some(3.0), Some(1001.0))
        );
        assert_eq!(range("std.inspect.surface", "min_area"), (Some(1.0), None));
        assert_eq!(
            range("std.inspect.surface", "scratch_elongation"),
            (Some(1.0), None)
        );
        assert_eq!(
            range("std.inspect.presence", "threshold"),
            (Some(0.0), Some(255.0))
        );
        assert_eq!(
            range("std.inspect.presence", "min_coverage"),
            (Some(0.0), Some(1.0))
        );
    }

    /// Vision diagnostics as vector overlays: every result of the
    /// inspection tools draws through its type's overlay, in the frame of
    /// its values.
    #[test]
    fn inspection_results_draw_as_vector_overlays() {
        let registry = crate::test_support::registry();
        let shapes = |v: &Value| {
            let overlays = registry.overlays_of(v).unwrap();
            assert_eq!(overlays.len(), 1);
            assert_eq!(overlays[0].frame, "image");
            overlays[0].shapes.len()
        };
        // Width samples: a station, and the line between the edges when
        // the caliper found a pair.
        let image = render(160, 80, 200.0, 30.0, |x, y| {
            !(30.0..46.0).contains(&x) && (38.0..44.0).contains(&y)
        });
        let o = run_node(
            "std.inspect.gaps",
            &[
                ("image", Value::Image(image)),
                ("region", rotated(80.0, 40.0, 120.0, 24.0)),
                ("samples", Value::Int(12)),
            ],
        )
        .unwrap();
        let all = samples(&o);
        assert_eq!(shapes(&all[0]), 2);
        assert_eq!(shapes(&all[1]), 1, "the closed station: a point only");
        // Presence: a present component is its region, an absent one is
        // crossed out.
        let o = run_node(
            "std.inspect.presence",
            &[
                ("image", Value::Image(board(0.0, 0.0, 0.0))),
                ("regions", expected("image")),
            ],
        )
        .unwrap();
        let items = out(&o, "items").as_list().unwrap().items().to_vec();
        assert_eq!(shapes(&items[0]), 1);
        assert_eq!(shapes(&items[3]), 3);
        // Surface defects draw as their region (a blob).
        let o = run_node(
            "std.inspect.surface",
            &[("image", Value::Image(surface_image(true)))],
        )
        .unwrap();
        let defects = out(&o, "defects").as_list().unwrap().items().to_vec();
        assert!(!defects.is_empty());
        for defect in &defects {
            assert!(shapes(defect) >= 1);
        }
    }

    fn ring_path(cx: f64, cy: f64, r: f64, n: usize) -> Value {
        let vertices = (0..n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                crate::fitting::point_value(cx + r * a.cos(), cy + r * a.sin(), "image")
            })
            .collect();
        Value::structure(
            POLYGON,
            vec![f("vertices", Value::list(POINT.into(), vertices).unwrap())],
        )
    }

    /// A bright bead 6 px wide on a circle of radius 30, missing where
    /// `gap` says.
    fn bead_image(dx: f64, gap: impl Fn(f64) -> bool + 'static) -> Image {
        render(140, 140, 30.0, 200.0, move |x, y| {
            let (u, v) = (x - 70.0 - dx, y - 70.0);
            let r = u.hypot(v);
            let a = v.atan2(u).to_degrees();
            (27.0..33.0).contains(&r) && !gap(a)
        })
    }

    fn inspect_bead(image: Image, extra: &[(&'static str, Value)]) -> Outputs {
        let mut inputs = vec![
            ("image", Value::Image(image)),
            ("path", ring_path(70.0, 70.0, 30.0, 72)),
            ("closed", Value::Bool(true)),
            ("samples", Value::Int(36)),
            ("search_length", Value::Float(16.0)),
            ("lower", Value::Float(5.0)),
            ("upper", Value::Float(7.0)),
        ];
        inputs.extend(extra.iter().cloned());
        run_node("std.inspect.bead", &inputs).unwrap()
    }

    fn segments(o: &Outputs) -> Vec<(i64, i64, i64)> {
        out(o, "missing")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|v| {
                let s = v.as_struct().unwrap();
                let int = |n: &str| match s.field(n) {
                    Some(Value::Int(i)) => *i,
                    _ => panic!(),
                };
                (int("first"), int("last"), int("samples"))
            })
            .collect()
    }

    #[test]
    fn a_bead_is_measured_along_its_path_and_gaps_are_segments() {
        // Stations at 5°, 15°, …; the bead is missing from 0° to 40°.
        let o = inspect_bead(bead_image(0.0, |a| (0.0..40.0).contains(&a)), &[]);
        for v in samples(&o) {
            if let Some(w) = sample_width(&v) {
                assert!((w - 6.0).abs() < 0.15, "{w}");
            }
        }
        assert_eq!(segments(&o), vec![(0, 3, 4)]);
        assert!(matches!(out(&o, "continuous"), Value::Bool(false)));
        let spacing = std::f64::consts::TAU * 30.0 / 36.0;
        let longest = number(out(&o, "longest_missing")).unwrap();
        // The path is a 72-gon: its length is a little under the circle's.
        assert!((longest - 4.0 * spacing).abs() < 0.1, "{longest}");
        assert_eq!(width_stat(&o, "valid"), 32.0);
        assert_eq!(width_stat(&o, "out_of_tolerance"), 0.0);
        // A gap across 0° wraps around: one segment from 34 to 1.
        let wrapped = inspect_bead(bead_image(0.0, |a| (-20.0..20.0).contains(&a)), &[]);
        assert_eq!(segments(&wrapped), vec![(34, 1, 4)]);
        // A complete bead is continuous.
        let whole = inspect_bead(bead_image(0.0, |_| false), &[]);
        assert!(segments(&whole).is_empty());
        assert!(matches!(out(&whole, "continuous"), Value::Bool(true)));
        assert!(matches!(out(&whole, "all_within"), Value::Bool(true)));
    }

    #[test]
    fn a_displaced_bead_shows_its_offset() {
        // The bead 2 px to the right of its path: offsets 2·cos(angle).
        let o = inspect_bead(
            bead_image(2.0, |_| false),
            &[("max_offset", Value::Float(1.0))],
        );
        let max = width_stat(&o, "max_offset");
        assert!((max - 2.0).abs() < 0.15, "{max}");
        // Where |2·cos| > 1 the sample is out of tolerance: 2/3 of them.
        let out_of = width_stat(&o, "out_of_tolerance");
        assert!((22.0..=26.0).contains(&out_of), "{out_of}");
        assert!(matches!(out(&o, "all_within"), Value::Bool(false)));
    }

    #[test]
    fn width_tools_refuse_bad_settings() {
        let image = bead_image(0.0, |_| false);
        let e = run_node(
            "std.inspect.bead",
            &[
                ("image", Value::Image(image.clone())),
                ("path", ring_path(70.0, 70.0, 30.0, 72)),
                ("lower", Value::Float(8.0)),
                ("upper", Value::Float(5.0)),
            ],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("invalid-range"));
        let point = Value::structure(
            POLYGON,
            vec![f(
                "vertices",
                Value::list(
                    POINT.into(),
                    vec![crate::fitting::point_value(1.0, 1.0, "image")],
                )
                .unwrap(),
            )],
        );
        let e = run_node(
            "std.inspect.bead",
            &[("image", Value::Image(image.clone())), ("path", point)],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("invalid-region"));
        let e = run_node(
            "std.inspect.gaps",
            &[
                ("image", Value::Image(image)),
                ("region", rotated(70.0, 70.0, 40.0, 10.0)),
                ("samples", Value::Int(0)),
            ],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("value-out-of-range"));
    }

    /// A gap in a part turned 90° and moved: the region in the part's
    /// frame finds it through the fixture, results in the image's frame.
    #[test]
    fn gaps_follow_a_fixture() {
        // The part's x axis points down the image from (100, 20); its gap
        // (5 px, part y from 8 to 13) is then a vertical band x 87..92.
        let image = render(140, 140, 200.0, 30.0, |x, y| {
            (87.0..92.0).contains(&x) && (20.0..120.0).contains(&y)
        });
        let pose = Tf {
            from: "part".into(),
            to: "image".into(),
            x: 100.0,
            y: 20.0,
            theta: std::f64::consts::FRAC_PI_2,
            scale: 1.0,
        }
        .value()
        .unwrap();
        let fixture = run_node(
            "std.fixture.found_in",
            &[("pose", pose), ("image", Value::Image(image.clone()))],
        )
        .unwrap()
        .remove(0)
        .1;
        let region = Value::structure(
            ROTATED_RECTANGLE,
            vec![
                f("center", crate::fitting::point_value(50.0, 10.5, "part")),
                f("width", Value::Float(80.0)),
                f("height", Value::Float(20.0)),
                f("angle", crate::quantities::degrees_value(0.0)),
            ],
        );
        let o = run_node(
            "std.inspect.gaps",
            &[
                ("image", Value::Image(image)),
                ("region", region),
                ("fixture", Value::some(fixture)),
                ("samples", Value::Int(5)),
            ],
        )
        .unwrap();
        assert_eq!(width_stat(&o, "valid"), 5.0);
        assert!((width_stat(&o, "mean") - 5.0).abs() < 0.05);
        let first = samples(&o)[0]
            .as_struct()
            .unwrap()
            .field("position")
            .unwrap()
            .clone();
        let at = as_p(&first).unwrap();
        // Part (18, 10.5) is image (100 − 10.5, 20 + 18).
        assert!(
            (at.x - 89.5).abs() < 1e-6 && (at.y - 38.0).abs() < 1e-6,
            "{at:?}"
        );
    }

    // ----------------------------------------------------------- surface

    /// The care region is all the surface inspection reads: working on its
    /// bounding box gives the outputs of the whole image, wherever the care
    /// mask lies (inside, on the image's edge, a ring that is not a
    /// rectangle) and through a placed image.
    #[test]
    fn surface_on_the_care_region_equals_the_whole_image() {
        let image =
            surface_image(true).with_spatial(ov_core::ImageSpatial::at("plate", -20.0, 7.5));
        let set = SurfaceSettings {
            window: 15,
            tolerance: 10.0,
            min_area: 3,
            elongation: 3.0,
            scratch_length: 12.0,
        };
        let ring = |x: u32, y: u32| {
            let (dx, dy) = (f64::from(x) - 90.0, f64::from(y) - 70.0);
            let r = (dx * dx + dy * dy).sqrt();
            (20.0..60.0).contains(&r)
        };
        let masks: [&dyn Fn(u32, u32) -> bool; 3] = [
            &|x, y| (30..170).contains(&x) && (20..100).contains(&y),
            &|x, y| x < 70 && y < 50,
            &ring,
        ];
        for care in masks {
            let mut data = vec![0u8; 200 * 120];
            for y in 0..120 {
                for x in 0..200 {
                    if care(x, y) {
                        data[(y * 200 + x) as usize] = 255;
                    }
                }
            }
            let care = Image::from_vec(200, 120, PixelFormat::Gray8, data)
                .unwrap()
                .derived_from(&image);
            let whole = inspect_surface(&image, Some(&care), &set, &Default::default()).unwrap();
            let o = crate::test_support::run_node_typed(
                "std.inspect.surface",
                &[
                    ("image", Value::Image(image.clone())),
                    ("care", Value::some(Value::Image(care.clone()))),
                    ("background_size", Value::Int(15)),
                    ("tolerance", Value::Float(10.0)),
                    ("min_area", Value::Int(3)),
                    ("scratch_elongation", Value::Float(3.0)),
                    ("scratch_length", Value::Float(12.0)),
                ],
                &[],
            )
            .unwrap();
            let get = |name: &str| {
                o.iter()
                    .find(|(p, _)| p.as_str() == name)
                    .unwrap()
                    .1
                    .clone()
            };
            let (Value::Image(mask), Value::Image(contrast)) = (get("mask"), get("contrast"))
            else {
                panic!()
            };
            assert_eq!(mask.data(), whole.mask.data());
            assert_eq!(contrast.data(), whole.contrast.data());
            assert_eq!(mask.spatial(), image.spatial());
            assert_eq!(
                serde_json::to_value(get("statistics")).unwrap(),
                serde_json::to_value(&whole.statistics).unwrap()
            );
            let defects = get("defects");
            let defects = defects.as_list().unwrap();
            assert_eq!(defects.len(), whole.defects.len());
            assert!(!defects.is_empty());
            // Geometry equal up to rounding (sums of other coordinates).
            for (a, b) in defects.items().iter().zip(&whole.defects) {
                let (a, b) = (
                    serde_json::to_value(a).unwrap(),
                    serde_json::to_value(b).unwrap(),
                );
                assert_eq!(a["kind"], b["kind"]);
                close_json(&a, &b);
            }
        }
    }

    fn close_json(a: &serde_json::Value, b: &serde_json::Value) {
        match (a, b) {
            (serde_json::Value::Number(x), serde_json::Value::Number(y)) => {
                let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                assert!((x - y).abs() <= 1e-9 * x.abs().max(1.0), "{x} vs {y}");
            }
            (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
                assert_eq!(x.len(), y.len());
                for (k, v) in x {
                    close_json(v, &y[k]);
                }
            }
            (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
                assert_eq!(x.len(), y.len());
                for (v, w) in x.iter().zip(y) {
                    close_json(v, w);
                }
            }
            _ => assert_eq!(a, b),
        }
    }

    /// 200 × 120, lit from the left (100 → 160) with a fine texture of ±4,
    /// a bright spot (r 3) at (40, 30), a dark spot (r 3) at (150, 90) and a
    /// dark scratch 2 px wide from (60, 80) to (120, 70).
    fn surface_image(flaws: bool) -> Image {
        let mut data = Vec::with_capacity(200 * 120);
        for y in 0..120 {
            for x in 0..200 {
                let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let mut v = 100.0 + 60.0 * fx / 200.0 + 4.0 * ((fx * 1.3).sin() * (fy * 0.9).cos());
                if flaws {
                    if (fx - 40.0).hypot(fy - 30.0) < 3.0 {
                        v += 60.0;
                    }
                    if (fx - 150.0).hypot(fy - 90.0) < 3.0 {
                        v -= 60.0;
                    }
                    // Distance to the scratch's segment.
                    let (ax, ay, bx, by) = (60.0, 80.0, 120.0, 70.0);
                    let t = (((fx - ax) * (bx - ax) + (fy - ay) * (by - ay))
                        / ((bx - ax).powi(2) + (by - ay).powi(2)))
                    .clamp(0.0, 1.0);
                    let d = (fx - ax - t * (bx - ax)).hypot(fy - ay - t * (by - ay));
                    if d < 1.0 {
                        v -= 50.0;
                    }
                }
                data.push(v.round().clamp(0.0, 255.0) as u8);
            }
        }
        Image::from_vec(200, 120, PixelFormat::Gray8, data).unwrap()
    }

    fn surface_stat(o: &Outputs, name: &str) -> f64 {
        match out(o, "statistics").as_struct().and_then(|s| s.field(name)) {
            Some(Value::Int(v)) => *v as f64,
            Some(Value::Float(v)) => *v,
            other => panic!("{name}: {other:?}"),
        }
    }

    fn kinds(o: &Outputs) -> Vec<String> {
        let mut k: Vec<String> = out(o, "defects")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|d| match d.as_struct().unwrap().field("kind") {
                Some(Value::String(k)) => k.to_string(),
                _ => panic!(),
            })
            .collect();
        k.sort();
        k
    }

    #[test]
    fn surface_defects_are_found_and_classified() {
        let clean = run_node(
            "std.inspect.surface",
            &[("image", Value::Image(surface_image(false)))],
        )
        .unwrap();
        // Uneven lighting and texture are not defects.
        assert!(kinds(&clean).is_empty(), "{:?}", kinds(&clean));
        assert_eq!(surface_stat(&clean, "defect_ratio"), 0.0);
        assert!(surface_stat(&clean, "mean_deviation") < 4.0);
        let flawed = run_node(
            "std.inspect.surface",
            &[("image", Value::Image(surface_image(true)))],
        )
        .unwrap();
        assert_eq!(kinds(&flawed), vec!["bright_spot", "dark_spot", "scratch"]);
        assert_eq!(surface_stat(&flawed, "scratches"), 1.0);
        let ratio = surface_stat(&flawed, "defect_ratio");
        assert!(ratio > 0.0 && ratio < 0.01, "{ratio}");
        // The bright spot's region is where it was drawn.
        let defects = out(&flawed, "defects").as_list().unwrap().items().to_vec();
        let bright = defects
            .iter()
            .find(|d| matches!(d.as_struct().unwrap().field("kind"), Some(Value::String(k)) if &**k == "bright_spot"))
            .unwrap();
        let centroid = field(field(bright, "region").unwrap(), "centroid").unwrap();
        let c = as_p(centroid).unwrap();
        assert!(
            (c.x - 40.0).abs() < 0.5 && (c.y - 30.0).abs() < 0.5,
            "{c:?}"
        );
        assert!(number(field(bright, "contrast").unwrap()).unwrap() > 25.0);
    }

    #[test]
    fn the_care_mask_limits_a_surface_inspection() {
        // Inspect x ≥ 130 only: the dark spot; the bright spot and the
        // scratch (x 60 to 120) lie outside.
        let care = render(200, 120, 0.0, 255.0, |x, _| x >= 130.0);
        let o = run_node(
            "std.inspect.surface",
            &[
                ("image", Value::Image(surface_image(true))),
                ("care", Value::some(Value::Image(care))),
            ],
        )
        .unwrap();
        assert_eq!(kinds(&o), vec!["dark_spot"]);
        assert_eq!(surface_stat(&o, "inspected_pixels"), 70.0 * 120.0);
        let e = run_node(
            "std.inspect.surface",
            &[
                ("image", Value::Image(surface_image(true))),
                ("background_size", Value::Int(30)),
            ],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("value-out-of-range"));
    }

    // ---------------------------------------------------------- presence

    fn part_rect(cx: f64, cy: f64, w: f64, h: f64, frame: &str) -> Value {
        Value::structure(
            ROTATED_RECTANGLE,
            vec![
                f("center", crate::fitting::point_value(cx, cy, frame)),
                f("width", Value::Float(w)),
                f("height", Value::Float(h)),
                f("angle", crate::quantities::degrees_value(0.0)),
            ],
        )
    }

    fn states(o: &Outputs) -> Vec<String> {
        out(o, "items")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|v| {
                v.as_struct()
                    .unwrap()
                    .field("state")
                    .unwrap()
                    .as_enum()
                    .unwrap()
                    .variant()
                    .as_str()
                    .to_owned()
            })
            .collect()
    }

    /// Bright components (12 × 8) on a dark board at (20, 20), (60, 20) and
    /// (20, 60); the one at (60, 60) is missing.
    fn board(dx: f64, dy: f64, turn: f64) -> Image {
        let (s, c) = turn.sin_cos();
        render(140, 140, 40.0, 220.0, move |x, y| {
            // Image → part coordinates.
            let (u, v) = (x - dx, y - dy);
            let (px, py) = (u * c + v * s, -u * s + v * c);
            [(20.0, 20.0), (60.0, 20.0), (20.0, 60.0)]
                .iter()
                .any(|(cx, cy)| (px - cx).abs() < 6.0 && (py - cy).abs() < 4.0)
        })
    }

    fn expected(frame: &str) -> Value {
        Value::list(
            ROTATED_RECTANGLE.into(),
            [(20.0, 20.0), (60.0, 20.0), (20.0, 60.0), (60.0, 60.0)]
                .iter()
                .map(|&(x, y)| part_rect(x, y, 10.0, 6.0, frame))
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn an_assembly_is_checked_component_by_component() {
        let o = run_node(
            "std.inspect.presence",
            &[
                ("image", Value::Image(board(0.0, 0.0, 0.0))),
                ("regions", expected("image")),
            ],
        )
        .unwrap();
        assert_eq!(states(&o), vec!["present", "present", "present", "absent"]);
        assert!(matches!(out(&o, "complete"), Value::Bool(false)));
        assert!(matches!(out(&o, "absent"), Value::Int(1)));
        // Mean intensity of a present component: the bright level.
        let first = &out(&o, "items").as_list().unwrap().items()[0];
        let value = optional(field(first, "value").unwrap()).map(|v| number(v).unwrap());
        assert!((value.unwrap() - 220.0).abs() < 1e-9);
        // Foreground ratio, and a region half off the image: unknown.
        let mut regions = expected("image").as_list().unwrap().items().to_vec();
        regions.push(part_rect(138.0, 20.0, 10.0, 6.0, "image"));
        let o = run_node(
            "std.inspect.presence",
            &[
                ("image", Value::Image(board(0.0, 0.0, 0.0))),
                (
                    "regions",
                    Value::list(ROTATED_RECTANGLE.into(), regions).unwrap(),
                ),
                ("measure", variant_of(PRESENCE_MEASURE, "foreground_ratio")),
                ("present_min", Value::Float(0.5)),
                ("present_max", Value::Float(1.0)),
            ],
        )
        .unwrap();
        assert_eq!(
            states(&o),
            vec!["present", "present", "present", "absent", "unknown"]
        );
    }

    #[test]
    fn presence_follows_a_fixture() {
        // The board turned 25° and moved to (40, 10).
        let turn = 25f64.to_radians();
        let image = board(40.0, 10.0, turn);
        let pose = Tf {
            from: "board".into(),
            to: "image".into(),
            x: 40.0,
            y: 10.0,
            theta: turn,
            scale: 1.0,
        }
        .value()
        .unwrap();
        let fixture = run_node(
            "std.fixture.found_in",
            &[("pose", pose), ("image", Value::Image(image.clone()))],
        )
        .unwrap()
        .remove(0)
        .1;
        let o = run_node(
            "std.inspect.presence",
            &[
                ("image", Value::Image(image.clone())),
                ("regions", expected("board")),
                ("fixture", Value::some(fixture)),
            ],
        )
        .unwrap();
        assert_eq!(states(&o), vec!["present", "present", "present", "absent"]);
        // Without the fixture the frames differ.
        let e = run_node(
            "std.inspect.presence",
            &[
                ("image", Value::Image(image)),
                ("regions", expected("board")),
            ],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("frame-mismatch"));
    }
}
