//! Segmentation that starts from something a person points at: regions grown
//! from seed points, and pixels told apart by reference colours; and the
//! thinning of gradients to lines one pixel wide. Plain Rust, in every build.
//! Results are the shared ones of `segmentation.rs` (ADR 0038): label images,
//! fields and masks, in the frame and with the source of their image.

use std::collections::VecDeque;

use ov_core::threads::in_parts;
use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type,
    TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::geometry::{POINT, list_xy};
use crate::segmentation::{CONNECTIVITY, Connectivity, Labels, connectivity_input};

/// A colour regions are looked for by, with how far from it still counts.
pub const COLOUR_CLASS: TypeId = TypeId::from_static("std.segment.colour_class");
/// What a pixel is compared with when a region grows.
const CRITERION: TypeId = TypeId::from_static("std.segment.grow_criterion");
const CATEGORY: &str = "Segmentation";
/// Rows are shared out among threads in parts of at least this many pixels.
const PART: usize = 65_536;

fn refuse(code: &'static str, message: String) -> NodeError {
    NodeError::invalid_input(message).with_code(code)
}

// ---------------------------------------------------------------------
// Growing regions

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Criterion {
    Seed,
    Mean,
    Neighbour,
}

#[derive(Clone, Copy, Debug)]
pub struct Growth {
    pub criterion: Criterion,
    pub connectivity: Connectivity,
    pub tolerance: f64,
    /// A region stops at this many pixels; 0 for no limit.
    pub at_most: usize,
}

/// The values of a pixel, up to three.
type Pixel = [f64; 3];

fn values_of(image: &Image) -> Result<Vec<Pixel>, NodeError> {
    let mut all = Vec::with_capacity(image.pixel_count());
    let one = |v: f64| [v, 0.0, 0.0];
    for row in image.rows() {
        match image.format() {
            PixelFormat::Gray8 => all.extend(row.iter().map(|&v| one(f64::from(v)))),
            PixelFormat::Gray16 => all.extend(
                row.chunks_exact(2)
                    .map(|v| one(f64::from(u16::from_le_bytes([v[0], v[1]])))),
            ),
            PixelFormat::Gray32F => all.extend(
                row.chunks_exact(4)
                    .map(|v| one(f64::from(f32::from_le_bytes([v[0], v[1], v[2], v[3]])))),
            ),
            PixelFormat::Rgb8 => all.extend(
                row.chunks_exact(3)
                    .map(|v| [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]),
            ),
            other => {
                return Err(refuse(
                    "unsupported-format",
                    format!("regions grow in gray8, gray16, gray32f or rgb8 images, not {other}"),
                ));
            }
        }
    }
    Ok(all)
}

/// The largest difference of any channel: every channel has to be close.
/// Beyond any tolerance when a value is not a number.
fn apart(a: &Pixel, b: &Pixel) -> f64 {
    let mut most = 0.0;
    for (a, b) in a.iter().zip(b) {
        let d = (a - b).abs();
        if d.is_nan() {
            return f64::INFINITY;
        }
        most = f64::max(most, d);
    }
    most
}

const AROUND: [(i64, i64); 8] = [
    (0, -1),
    (-1, 0),
    (1, 0),
    (0, 1),
    (-1, -1),
    (1, -1),
    (-1, 1),
    (1, 1),
];

/// Grows a region from each seed pixel in turn; a pixel belongs to the first
/// region that reaches it. Breadth first, neighbours in a fixed order, so the
/// same image and seeds give the same regions. A seed outside the image, not
/// allowed, or inside an earlier region grows nothing. Returns the labels and
/// the number of pixels per seed.
pub fn grow(
    image: &Image,
    within: Option<&Image>,
    seeds: &[(i64, i64)],
    how: Growth,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Labels, Vec<usize>), NodeError> {
    let (w, h) = (i64::from(image.width()), i64::from(image.height()));
    let pixels = values_of(image)?;
    let mut labels = vec![0i32; pixels.len()];
    let allowed = |x: i64, y: i64| within.is_none_or(|m| m.row(y as usize)[x as usize] != 0);
    let around = match how.connectivity {
        Connectivity::Four => &AROUND[..4],
        Connectivity::Eight => &AROUND[..],
    };
    let full = |area: usize| how.at_most != 0 && area >= how.at_most;
    let mut areas = Vec::with_capacity(seeds.len());
    let mut edge = VecDeque::new();
    for (i, &(sx, sy)) in seeds.iter().enumerate() {
        let inside = (0..w).contains(&sx) && (0..h).contains(&sy);
        if !inside || labels[(sy * w + sx) as usize] != 0 || !allowed(sx, sy) {
            areas.push(0);
            continue;
        }
        let label = i32::try_from(i + 1).unwrap_or(i32::MAX);
        let seed = pixels[(sy * w + sx) as usize];
        let mut sum = seed;
        let mut area = 1usize;
        labels[(sy * w + sx) as usize] = label;
        edge.clear();
        edge.push_back((sx, sy));
        while let Some((x, y)) = edge.pop_front() {
            if full(area) {
                break;
            }
            let here = pixels[(y * w + x) as usize];
            for (dx, dy) in around {
                let (nx, ny) = (x + dx, y + dy);
                if !(0..w).contains(&nx) || !(0..h).contains(&ny) || full(area) {
                    continue;
                }
                let at = (ny * w + nx) as usize;
                if labels[at] != 0 || !allowed(nx, ny) {
                    continue;
                }
                let like = match how.criterion {
                    Criterion::Seed => seed,
                    Criterion::Neighbour => here,
                    Criterion::Mean => sum.map(|v| v / area as f64),
                };
                if apart(&pixels[at], &like) > how.tolerance {
                    continue;
                }
                labels[at] = label;
                for (s, v) in sum.iter_mut().zip(&pixels[at]) {
                    *s += v;
                }
                area += 1;
                if area % PART == 0 && cancelled() {
                    return Err(NodeError::cancelled());
                }
                edge.push_back((nx, ny));
            }
        }
        areas.push(area);
    }
    let labels = Labels {
        width: image.width(),
        height: image.height(),
        values: labels,
        count: i32::try_from(seeds.len()).unwrap_or(i32::MAX),
    };
    Ok((labels, areas))
}

/// Refuses two images whose pixels are not the same places.
fn same_places(a: &Image, b: &Image, what: &str) -> Result<(), NodeError> {
    if (a.width(), a.height()) != (b.width(), b.height()) {
        return Err(refuse(
            "size-mismatch",
            format!(
                "{what} are {}×{} and {}×{}",
                a.width(),
                a.height(),
                b.width(),
                b.height()
            ),
        ));
    }
    let alike = |x, y| {
        let (p, q) = (
            a.spatial().pixel_to_frame(x, y),
            b.spatial().pixel_to_frame(x, y),
        );
        (p.0 - q.0).abs() <= 1e-9 && (p.1 - q.1).abs() <= 1e-9
    };
    if a.frame() == b.frame() && alike(0.0, 0.0) && alike(1.0, 0.0) && alike(0.0, 1.0) {
        return Ok(());
    }
    Err(refuse(
        "frame-mismatch",
        format!(
            "{what} are not placed alike (frames `{}` and `{}`); resample one onto the other first",
            a.frame(),
            b.frame()
        ),
    ))
}

fn counts(areas: &[usize]) -> Result<Value, NodeError> {
    let items = areas
        .iter()
        .map(|&a| Value::Int(i64::try_from(a).unwrap_or(i64::MAX)))
        .collect();
    Value::list(core_types::INT.into(), items).map_err(|e| NodeError::internal(e.to_string()))
}

/// A finite number that is not negative.
fn amount(ctx: &ExecContext<'_>, port: &str) -> Result<f64, NodeError> {
    let v: f64 = ctx.input(port)?;
    if v.is_finite() && v >= 0.0 {
        return Ok(v);
    }
    Err(refuse(
        "value-out-of-range",
        format!("`{port}` is at least 0, not {v}"),
    ))
}

fn grow_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let within = match ctx.input_value("within")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(i)) => Some(i.clone()),
            _ => None,
        },
        Value::Image(i) => Some(i.clone()),
        _ => None,
    };
    if let Some(mask) = &within {
        if mask.format() != PixelFormat::Gray8 {
            return Err(refuse(
                "unsupported-format",
                format!("a mask is gray8, not {}", mask.format()),
            ));
        }
        same_places(&image, mask, "the image and the mask")?;
    }
    let to_pixels = image.spatial().to_frame.inverse().ok_or_else(|| {
        refuse(
            "pixel-mapping-unsupported",
            "the image's pixel mapping cannot be inverted".into(),
        )
    })?;
    let list = ctx
        .input_value("seeds")?
        .as_list()
        .ok_or_else(|| NodeError::internal("seeds are a list"))?;
    for seed in list.items() {
        if let Some(Value::String(frame)) = seed.as_struct().and_then(|s| s.field("frame"))
            && &**frame != image.frame()
        {
            return Err(refuse(
                "frame-mismatch",
                format!(
                    "a seed is in frame `{frame}` but the image is in `{}`",
                    image.frame()
                ),
            ));
        }
    }
    let seeds: Vec<(i64, i64)> = list_xy(list)?
        .iter()
        .map(|p| to_pixels.apply(p.x, p.y))
        .map(|(x, y)| (x.floor() as i64, y.floor() as i64))
        .collect();
    let at_most: i64 = ctx.input("maximum_area")?;
    let how = Growth {
        criterion: match ctx.input_variant("criterion")? {
            "mean" => Criterion::Mean,
            "neighbour" => Criterion::Neighbour,
            _ => Criterion::Seed,
        },
        connectivity: connectivity_input(ctx)?,
        tolerance: amount(ctx, "tolerance")?,
        at_most: usize::try_from(at_most).map_err(|_| {
            refuse(
                "value-out-of-range",
                format!("`maximum_area` is at least 0, not {at_most}"),
            )
        })?,
    };
    let (labels, areas) = grow(&image, within.as_ref(), &seeds, how, &|| ctx.is_cancelled())?;
    ctx.set_output("areas", counts(&areas)?)?;
    ctx.set_output("labels", labels.to_image(&image)?)
}

// ---------------------------------------------------------------------
// Reference colours

/// sRGB (0 to 255) as CIE L*a*b* of the D65 white point.
pub fn lab(rgb: [f64; 3]) -> [f64; 3] {
    lab_of(rgb.map(linear))
}

fn linear(v: f64) -> f64 {
    let c = v / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn lab_of([r, g, b]: [f64; 3]) -> [f64; 3] {
    // IEC 61966-2-1, divided by the white point it implies, so that white is
    // exactly (100, 0, 0).
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.0890;
    let f = |t: f64| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

#[derive(Clone, Debug)]
pub struct ColourClass {
    pub lab: [f64; 3],
    pub tolerance: f64,
}

/// For every pixel the number (from 1) of the class whose colour is nearest
/// among those it is within the tolerance of; 0 where there is none.
pub fn classify(image: &Image, classes: &[ColourClass]) -> Result<Labels, NodeError> {
    if image.format() != PixelFormat::Rgb8 {
        return Err(refuse(
            "unsupported-format",
            format!(
                "colours are told apart in rgb8 images, not {}",
                image.format()
            ),
        ));
    }
    let table: Vec<f64> = (0..256).map(|v| linear(f64::from(v))).collect();
    let nearest = |rgb: [u8; 3]| -> i32 {
        let here = lab_of(rgb.map(|v| table[v as usize]));
        let mut best = (f64::INFINITY, 0);
        for (class, number) in classes.iter().zip(1..) {
            let d = (0..3)
                .map(|c| (here[c] - class.lab[c]).powi(2))
                .sum::<f64>();
            if d <= class.tolerance * class.tolerance && d < best.0 {
                best = (d, number);
            }
        }
        best.1
    };
    let (w, h) = (image.width() as usize, image.height() as usize);
    let parts = in_parts(h, PART.div_ceil(w.max(1)), usize::MAX, |rows| {
        let mut labels = Vec::with_capacity(rows.len() * w);
        // Neighbours often have the same colour.
        let mut last = ([0; 3], nearest([0; 3]));
        for y in rows {
            for rgb in image.row(y).chunks_exact(3) {
                let rgb = [rgb[0], rgb[1], rgb[2]];
                if rgb != last.0 {
                    last = (rgb, nearest(rgb));
                }
                labels.push(last.1);
            }
        }
        labels
    });
    Ok(Labels {
        width: image.width(),
        height: image.height(),
        values: parts.concat(),
        count: i32::try_from(classes.len()).unwrap_or(i32::MAX),
    })
}

fn colours_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let list = ctx
        .input_value("classes")?
        .as_list()
        .ok_or_else(|| NodeError::internal("classes are a list"))?;
    let mut classes = Vec::new();
    for (i, item) in list.items().iter().enumerate() {
        let number = |id: &str| match item.as_struct().and_then(|s| s.field(id)) {
            Some(Value::Int(v)) => Ok(*v as f64),
            Some(Value::Float(v)) => Ok(*v),
            _ => Err(NodeError::internal(format!("a colour class has `{id}`"))),
        };
        let rgb = [number("red")?, number("green")?, number("blue")?];
        let tolerance = number("tolerance")?;
        if rgb.iter().any(|v| !(0.0..=255.0).contains(v)) || tolerance.is_nan() || tolerance < 0.0 {
            return Err(refuse(
                "value-out-of-range",
                format!(
                    "class {} has a channel outside 0 to 255 or a tolerance below 0",
                    i + 1
                ),
            ));
        }
        classes.push(ColourClass {
            lab: lab(rgb),
            tolerance,
        });
    }
    let labels = classify(&image, &classes)?;
    let mut areas = vec![0usize; classes.len() + 1];
    for &label in &labels.values {
        areas[label as usize] += 1;
    }
    ctx.set_output("areas", counts(&areas[1..])?)?;
    ctx.set_output("labels", labels.to_image(&image)?)
}

// ---------------------------------------------------------------------
// Thinning gradients

fn row_of(image: &Image, y: usize) -> Vec<f32> {
    image
        .row(y)
        .chunks_exact(4)
        .take(image.width() as usize)
        .map(|v| f32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        .collect()
}

/// The magnitude of the gradient `(dx, dy)` where it is largest along its own
/// direction, 0 elsewhere. The two magnitudes compared with lie between
/// pixels and are interpolated; outside the image there is none. Of two equal
/// ones the first along the gradient is kept, so an edge is one pixel wide.
pub fn thin(dx: &Image, dy: &Image) -> Result<Vec<f32>, NodeError> {
    for image in [dx, dy] {
        if image.format() != PixelFormat::Gray32F {
            return Err(refuse(
                "unsupported-format",
                format!(
                    "a derivative is a signed gray32f field, not {}",
                    image.format()
                ),
            ));
        }
    }
    same_places(dx, dy, "the two derivatives")?;
    let (w, h) = (dx.width() as usize, dx.height() as usize);
    let smallest = PART.div_ceil(w.max(1));
    let magnitudes: Vec<f32> = in_parts(h, smallest, usize::MAX, |rows| {
        let mut all = Vec::with_capacity(rows.len() * w);
        for y in rows {
            for (gx, gy) in row_of(dx, y).into_iter().zip(row_of(dy, y)) {
                let m = gx.hypot(gy);
                // What cannot be compared is no edge.
                all.push(if m.is_finite() { m } else { 0.0 });
            }
        }
        all
    })
    .concat();
    let at = |x: isize, y: isize| -> Option<f32> {
        let inside = x >= 0 && y >= 0 && x < w as isize && y < h as isize;
        inside.then(|| magnitudes[y as usize * w + x as usize])
    };
    let kept_at = |x: usize, y: usize, gx: f32, gy: f32| -> f32 {
        let here = magnitudes[y * w + x];
        if here == 0.0 {
            return 0.0;
        }
        let (x, y) = (x as isize, y as isize);
        // One step along the larger component, a part of one along the other.
        let (sx, sy) = (gx.signum() as isize, gy.signum() as isize);
        let (straight, part) = if gx.abs() >= gy.abs() {
            ((sx, 0), gy.abs() / gx.abs())
        } else {
            ((0, sy), gx.abs() / gy.abs())
        };
        let side = |d: isize| {
            let near = at(x + d * straight.0, y + d * straight.1).unwrap_or(0.0);
            // At the border one of the two may be missing: the other stands
            // for both, or an edge would seem to end there.
            let far = if part == 0.0 {
                near
            } else {
                at(x + d * sx, y + d * sy).unwrap_or(near)
            };
            near * (1.0 - part) + far * part
        };
        if here > side(-1) && here >= side(1) {
            here
        } else {
            0.0
        }
    };
    let parts = in_parts(h, smallest, usize::MAX, |rows| {
        let mut kept = Vec::with_capacity(rows.len() * w);
        for y in rows {
            let gradient = row_of(dx, y).into_iter().zip(row_of(dy, y));
            kept.extend(
                gradient
                    .enumerate()
                    .map(|(x, (gx, gy))| kept_at(x, y, gx, gy)),
            );
        }
        kept
    });
    Ok(parts.concat())
}

fn thin_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let dx: Image = ctx.input("horizontal")?;
    let dy: Image = ctx.input("vertical")?;
    let least = amount(ctx, "minimum")?;
    let kept = thin(&dx, &dy)?;
    let mut field = Vec::with_capacity(kept.len() * 4);
    let mut mask = Vec::with_capacity(kept.len());
    for m in kept {
        let counts = m > 0.0 && f64::from(m) >= least;
        field.extend_from_slice(&(if counts { m } else { 0.0 }).to_le_bytes());
        mask.push(if counts { 255 } else { 0 });
    }
    let image = |format, data| {
        Image::from_vec(dx.width(), dx.height(), format, data)
            .map(|image| Value::Image(image.derived_from(&dx)))
            .map_err(|e| NodeError::internal(e.to_string()))
    };
    ctx.set_output("magnitude", image(PixelFormat::Gray32F, field)?)?;
    ctx.set_output("edges", image(PixelFormat::Gray8, mask)?)
}

// ---------------------------------------------------------------------

fn port(id: &'static str, name: &str, ty: impl Into<Type>, about: &str) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
}

fn out(id: &'static str, name: &str, ty: impl Into<Type>, about: &str) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
}

fn variant(id: &'static str, name: &str, about: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(about)
}

fn field(id: &'static str, name: &str, ty: TypeId, about: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(about)
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), ov_core::RegistryError> {
    use core_types::{FLOAT, IMAGE, INT, STRING};
    r.register_type(TypeDefinition::enumeration(
        CRITERION,
        "Growing Criterion",
        "What a pixel beside a region is compared with to decide whether it joins.",
        vec![
            variant(
                "seed",
                "The seed",
                "The value of the seed pixel: the region never drifts.",
            ),
            variant(
                "mean",
                "The region so far",
                "The mean of the pixels that joined before: the region follows its content.",
            ),
            variant(
                "neighbour",
                "The pixel beside it",
                "The pixel it is reached from: slow changes are followed, only steps stop it.",
            ),
        ],
    ));
    let class = TypeDefinition::structure(
        COLOUR_CLASS,
        "Colour Class",
        "A colour to look for (sRGB, 0 to 255 per channel) and how far from it a pixel still \
         belongs to the class, as a CIE 1976 colour difference: about 2 is just noticeable, 10 \
         to 30 covers a surface under even light.",
        vec![
            field("name", "Name", STRING, "What the colour stands for.")
                .with_default(Literal::String(String::new())),
            field("red", "Red", INT, "0 to 255."),
            field("green", "Green", INT, "0 to 255."),
            field("blue", "Blue", INT, "0 to 255."),
            field(
                "tolerance",
                "Tolerance",
                FLOAT,
                "The largest colour difference.",
            )
            .with_default(Literal::Float(15.0)),
        ],
    );
    r.register_type(class.clone());
    r.register_struct_nodes(&class, CATEGORY)?;
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.segment.grow"), "Grow Regions")
            .with_description(
                "Grows a region from each seed point over neighbouring pixels \
                whose value is within Tolerance of the reference that Compare \
                With names (every channel of an rgb8 image). Returns a gray32s \
                label image in which the region of the first seed is 1, of the \
                second 2, and so on, and the pixels of each region; a pixel \
                belongs to the first region that reaches it. A seed outside \
                the image or the mask, or inside an earlier region, grows \
                nothing (area 0). With Compare With set to the mean, the order \
                in which pixels join matters: it is breadth first and always \
                the same. Codes: `unsupported-format`, `size-mismatch`, \
                `frame-mismatch`, `value-out-of-range`.",
            )
            .with_category(CATEGORY)
            .with_input(port(
                "image",
                "Image",
                IMAGE,
                "gray8, gray16, gray32f or rgb8.",
            ))
            .with_input(port(
                "seeds",
                "Seeds",
                Type::list(POINT.into()),
                "Points in the image's frame.",
            ))
            .with_input(
                port(
                    "tolerance",
                    "Tolerance",
                    FLOAT,
                    "The largest difference, in the image's values.",
                )
                .with_default(Literal::Float(10.0))
                .with_range(Some(0.0), None),
            )
            .with_input(
                port(
                    "criterion",
                    "Compare With",
                    CRITERION,
                    "What a pixel has to be like.",
                )
                .with_default(Literal::String("seed".into())),
            )
            .with_input(
                port(
                    "connectivity",
                    "Connectivity",
                    CONNECTIVITY,
                    "Which pixels touch.",
                )
                .with_default(Literal::String("four".into())),
            )
            .with_input(
                port(
                    "within",
                    "Within",
                    Type::optional(IMAGE.into()),
                    "A gray8 mask (non-zero inside) regions do not leave.",
                )
                .with_default(Literal::Null),
            )
            .with_input(
                port(
                    "maximum_area",
                    "Maximum Area",
                    INT,
                    "Pixels at which a region stops growing; 0 for no limit.",
                )
                .with_default(Literal::Int(0))
                .with_range(Some(0.0), None)
                .advanced(),
            )
            .with_output(out(
                "labels",
                "Labels",
                IMAGE,
                "0 background, then one number per seed.",
            ))
            .with_output(out(
                "areas",
                "Areas",
                Type::list(INT.into()),
                "Pixels of each seed's region, in the order of the seeds.",
            )),
        stateless(grow_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.segment.colours"),
            "Segment Colours",
        )
        .with_description(
            "Assigns every pixel to the nearest of the reference colours whose \
            tolerance it is within. \
            The result is a gray32s label image with the number (1, 2, …) of \
            the class, and 0 where a pixel is farther from every class than \
            that class's tolerance. Distances are CIE 1976 colour differences \
            (L*a*b*, D65), which match perceived differences better than \
            differences of red, green and blue; lightness is part of them, so \
            the illumination must be constant. Separate regions of one colour \
            share one number: label the mask of a class to separate them. \
            Codes: `unsupported-format`, `value-out-of-range`.",
        )
        .with_category(CATEGORY)
        .with_input(port("image", "Image", IMAGE, "rgb8, sRGB."))
        .with_input(port(
            "classes",
            "Classes",
            Type::list(COLOUR_CLASS.into()),
            "The colours looked for.",
        ))
        .with_output(out("labels", "Labels", IMAGE, "The class of every pixel."))
        .with_output(out(
            "areas",
            "Areas",
            Type::list(INT.into()),
            "Pixels of each class.",
        )),
        stateless(colours_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.segment.thin_edges"),
            "Non-Maximum Suppression",
        )
        .with_description(
            "Thins a gradient to lines one pixel wide: keeps its magnitude where it is largest \
             along the gradient's own direction and sets it to 0 elsewhere. Takes the two signed \
             derivatives (as Sobel and Scharr give them), so no convention for angles is \
             involved. The magnitudes compared with are interpolated between pixels. Codes: \
             `unsupported-format`, `size-mismatch`, `frame-mismatch`, `value-out-of-range`.",
        )
        .with_category(CATEGORY)
        .with_input(port(
            "horizontal",
            "Horizontal",
            IMAGE,
            "The derivative along x, gray32f.",
        ))
        .with_input(port(
            "vertical",
            "Vertical",
            IMAGE,
            "The derivative along y, gray32f, of the same size and placement.",
        ))
        .with_input(
            port(
                "minimum",
                "Minimum",
                FLOAT,
                "The smallest magnitude that counts as an edge.",
            )
            .with_default(Literal::Float(0.0))
            .with_range(Some(0.0), None),
        )
        .with_output(out(
            "magnitude",
            "Magnitude",
            IMAGE,
            "gray32f: the magnitude on an edge, 0 elsewhere.",
        ))
        .with_output(out("edges", "Edges", IMAGE, "gray8: 255 on an edge.")),
        stateless(thin_node),
    );
    Ok(())
}

#[cfg(test)]
#[path = "grow_tests.rs"]
mod tests;
