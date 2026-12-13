//! A model's preprocessing as explicit, persistent configuration (ADR
//! 0058): what a model resource records under `preprocessing`, validated
//! when the resource is created, and applied by `ai.preprocess`. Nothing
//! is assumed: a model whose resource records no preprocessing is refused
//! (`no-preprocessing`), and every field that changes values is written in
//! the file. The verification of pretrained models found why
//! (fixtures/pretrained/README.md): SqueezeNet 1.0 needs BGR 0–255 minus
//! [104, 117, 123], not the RGB ImageNet statistics most models use.

use std::sync::Arc;

use ov_core::imaging::{Interpolation, letterbox, place_on_canvas, resample};
use ov_core::serde_json::{Value as Json, json};
use ov_core::{
    Affine2, CancellationToken, ElementType, HostData, Image, NodeError, PixelFormat, Quantization,
    Tensor, TensorPlacement,
};

/// Tensor layouts a model takes an image in.
pub const LAYOUTS: [&str; 4] = ["nchw", "nhwc", "chw", "hwc"];
/// Channel orders.
pub const CHANNELS: [&str; 3] = ["rgb", "bgr", "gray"];
/// Element types a preprocessed tensor can have.
pub const ELEMENTS: [&str; 3] = ["f32", "u8", "i8"];
/// How an image is cropped before it is resized.
pub const CROPS: [&str; 2] = ["none", "center_square"];
/// How an image is resized.
pub const RESIZES: [&str; 4] = ["none", "stretch", "letterbox", "height"];
/// Interpolations.
pub const INTERPOLATIONS: [&str; 3] = ["area", "bilinear", "nearest"];
/// How a width found from the aspect ratio is made whole.
pub const ROUNDINGS: [&str; 4] = ["round", "floor", "ceil", "ceil_up_to_pad"];

/// How the image is resized.
#[derive(Clone, Debug, PartialEq)]
pub struct Resize {
    /// `none`, `stretch`, `letterbox` or `height`.
    pub mode: String,
    pub width: u32,
    pub height: u32,
    pub interpolation: Interpolation,
    /// The value of letterbox margins (0–255 scale of the image).
    pub fill: f64,
    /// For `height`: how `height · w / h` becomes a whole width.
    pub rounding: String,
}

/// Padding added on the right and at the bottom after normalisation.
#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    pub min_width: u32,
    pub min_height: u32,
    /// Width and height are rounded up to a multiple of it (0 or 1: none),
    /// for models whose strides need it (Mask R-CNN's FPN: 32).
    pub multiple: u32,
    pub value: f64,
}

impl Pad {
    /// The padded size of a `w` × `h` image.
    pub fn padded(&self, w: usize, h: usize) -> (usize, usize) {
        let up = |n: usize| match self.multiple as usize {
            0 | 1 => n,
            m => n.div_ceil(m) * m,
        };
        (
            up(w.max(self.min_width as usize)),
            up(h.max(self.min_height as usize)),
        )
    }
}

/// What a model resource records under `preprocessing`.
#[derive(Clone, Debug, PartialEq)]
pub struct Preprocessing {
    /// The model input the tensor is for.
    pub input: String,
    pub element: ElementType,
    pub layout: String,
    pub channels: String,
    pub crop: String,
    pub resize: Resize,
    /// Applied to 0–255 values before the mean is subtracted.
    pub scale: f64,
    pub mean: Vec<f64>,
    pub std: Vec<f64>,
    pub pad: Option<Pad>,
    /// For an integer element: `q = round(v / scale) + zero_point`.
    pub quantization: Option<(f64, i64)>,
}

fn bad(message: String) -> NodeError {
    NodeError::invalid_input(message).with_code("invalid-preprocessing")
}

fn choice(
    value: Option<&Json>,
    key: &str,
    allowed: &[&str],
    default: Option<&str>,
) -> Result<String, NodeError> {
    match value {
        None | Some(Json::Null) => default
            .map(str::to_string)
            .ok_or_else(|| bad(format!("`{key}` is required ({})", allowed.join(", ")))),
        Some(Json::String(s)) if allowed.contains(&s.as_str()) => Ok(s.clone()),
        Some(other) => Err(bad(format!(
            "`{key}` is {other}; one of {} is expected",
            allowed.join(", ")
        ))),
    }
}

fn number(value: Option<&Json>, key: &str, default: f64) -> Result<f64, NodeError> {
    match value {
        None | Some(Json::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| bad(format!("`{key}` is {v}, not a finite number"))),
    }
}

fn size(value: Option<&Json>, key: &str) -> Result<u32, NodeError> {
    match value {
        None | Some(Json::Null) => Ok(0),
        Some(v) => v
            .as_u64()
            .filter(|n| *n <= 16_384)
            .map(|n| n as u32)
            .ok_or_else(|| bad(format!("`{key}` is {v}, not a size from 0 to 16384"))),
    }
}

fn numbers(value: Option<&Json>, key: &str, default: f64) -> Result<Vec<f64>, NodeError> {
    match value {
        None | Some(Json::Null) => Ok(vec![default]),
        Some(Json::Array(a)) if !a.is_empty() && a.len() <= 4 => a
            .iter()
            .map(|v| {
                v.as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| bad(format!("`{key}` holds {v}, not a finite number")))
            })
            .collect(),
        Some(v) => number(Some(v), key, default).map(|x| vec![x]),
    }
}

impl Preprocessing {
    /// Reads and checks a `preprocessing` object. `Ok(None)` for an empty
    /// object: the resource records no preprocessing.
    pub fn parse(spec: &Json) -> Result<Option<Preprocessing>, NodeError> {
        let Some(object) = spec.as_object() else {
            return if spec.is_null() {
                Ok(None)
            } else {
                Err(bad("`preprocessing` is not an object".into()))
            };
        };
        if object.is_empty() {
            return Ok(None);
        }
        const KEYS: [&str; 11] = [
            "input",
            "element",
            "layout",
            "channels",
            "crop",
            "resize",
            "scale",
            "mean",
            "std",
            "pad",
            "quantization",
        ];
        if let Some(unknown) = object.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(bad(format!(
                "`{unknown}` is not a preprocessing field ({})",
                KEYS.join(", ")
            )));
        }
        let input = object
            .get("input")
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| bad("`input`, the name of the model input, is required".into()))?
            .to_string();
        let element = choice(object.get("element"), "element", &ELEMENTS, None)?;
        let element = ElementType::parse(&element).ok_or_else(|| bad(format!("`{element}`")))?;
        let layout = choice(object.get("layout"), "layout", &LAYOUTS, None)?;
        let channels = choice(object.get("channels"), "channels", &CHANNELS, None)?;
        let crop = choice(object.get("crop"), "crop", &CROPS, Some("none"))?;
        let r = object.get("resize").cloned().unwrap_or_else(|| json!({}));
        if !r.is_object() {
            return Err(bad("`resize` is not an object".into()));
        }
        let mode = choice(r.get("mode"), "resize.mode", &RESIZES, Some("none"))?;
        let interpolation = choice(
            r.get("interpolation"),
            "resize.interpolation",
            &INTERPOLATIONS,
            (mode == "none").then_some("bilinear"),
        )?;
        let resize = Resize {
            width: size(r.get("width"), "resize.width")?,
            height: size(r.get("height"), "resize.height")?,
            interpolation: Interpolation::from_name(&interpolation)
                .unwrap_or(Interpolation::Bilinear),
            fill: number(r.get("fill"), "resize.fill", 0.0)?,
            rounding: choice(
                r.get("rounding"),
                "resize.rounding",
                &ROUNDINGS,
                Some("round"),
            )?,
            mode,
        };
        match resize.mode.as_str() {
            "stretch" | "letterbox" if resize.width == 0 || resize.height == 0 => {
                return Err(bad(format!(
                    "a `{}` resize needs `width` and `height`",
                    resize.mode
                )));
            }
            "height" if resize.height == 0 => {
                return Err(bad("a `height` resize needs `height`".into()));
            }
            _ => {}
        }
        let pad = match object.get("pad") {
            None | Some(Json::Null) => None,
            Some(p) if p.is_object() => Some(Pad {
                min_width: size(p.get("min_width"), "pad.min_width")?,
                min_height: size(p.get("min_height"), "pad.min_height")?,
                multiple: size(p.get("multiple"), "pad.multiple")?,
                value: number(p.get("value"), "pad.value", 0.0)?,
            }),
            Some(_) => return Err(bad("`pad` is not an object".into())),
        };
        let quantization = match object.get("quantization") {
            None | Some(Json::Null) => None,
            Some(q) => {
                let scale = number(q.get("scale"), "quantization.scale", 0.0)?;
                if scale <= 0.0 {
                    return Err(bad("`quantization.scale` must be above 0".into()));
                }
                let zero = q
                    .get("zero_point")
                    .map_or(Some(0), Json::as_i64)
                    .ok_or_else(|| bad("`quantization.zero_point` is not an integer".into()))?;
                Some((scale, zero))
            }
        };
        if quantization.is_some() && element == ElementType::F32 {
            return Err(bad(
                "`quantization` is for a u8 or i8 element, not f32".into()
            ));
        }
        let std = numbers(object.get("std"), "std", 1.0)?;
        if std.contains(&0.0) {
            return Err(bad("a standard deviation of 0 divides by zero".into()));
        }
        let c = if channels == "gray" { 1 } else { 3 };
        let mean = numbers(object.get("mean"), "mean", 0.0)?;
        for (key, list) in [("mean", &mean), ("std", &std)] {
            if list.len() != 1 && list.len() != c {
                return Err(bad(format!(
                    "`{key}` has {} values; {c} channels take 1 or {c}",
                    list.len()
                )));
            }
        }
        Ok(Some(Preprocessing {
            input,
            element,
            layout,
            channels,
            crop,
            resize,
            scale: number(object.get("scale"), "scale", 1.0)?,
            mean,
            std,
            pad,
            quantization,
        }))
    }

    /// The JSON Schema of a `preprocessing` object, for editors.
    pub fn schema() -> Json {
        let names = |list: &[&str]| json!(list);
        json!({
            "type": "object",
            "description": "How an image becomes the model's input tensor (ADR 0058). Nothing is assumed: every step a model needs is written here.",
            "properties": {
                "input": {"type": "string", "description": "Name of the model input the tensor is for."},
                "element": {"enum": names(&ELEMENTS), "description": "Element type of the tensor."},
                "layout": {"enum": names(&LAYOUTS), "description": "Axis order; n is a batch of one."},
                "channels": {"enum": names(&CHANNELS), "description": "Channel order; gray uses BT.601 luma."},
                "crop": {"enum": names(&CROPS), "description": "Crop before resizing: the centred square of the shorter side."},
                "resize": {
                    "type": "object",
                    "description": "How the image is resized.",
                    "properties": {
                        "mode": {"enum": names(&RESIZES), "description": "stretch to width × height, letterbox (keep the aspect ratio and pad), or height (keep the aspect ratio, width from it)."},
                        "width": {"type": "integer", "minimum": 0, "description": "Width (stretch, letterbox)."},
                        "height": {"type": "integer", "minimum": 0, "description": "Height."},
                        "interpolation": {"enum": names(&INTERPOLATIONS), "description": "area averages what each pixel covers (no aliasing when shrinking); bilinear and nearest sample."},
                        "fill": {"type": "number", "description": "Value of letterbox margins, 0–255."},
                        "rounding": {"enum": names(&ROUNDINGS), "description": "height mode: how height·w/h becomes a whole width; ceil_up_to_pad rounds up but not beyond max(floor, pad.min_width) (PaddleOCR)."}
                    }
                },
                "scale": {"type": "number", "description": "Factor applied to 0–255 values before the mean (1/255 for 0–1)."},
                "mean": {"type": "array", "items": {"type": "number"}, "description": "Subtracted per channel after scaling, in the channel order above."},
                "std": {"type": "array", "items": {"type": "number"}, "description": "Divided per channel after the mean."},
                "pad": {
                    "type": "object",
                    "description": "Padding on the right and bottom after normalisation, to a minimum size and then to a multiple.",
                    "properties": {
                        "min_width": {"type": "integer", "minimum": 0},
                        "min_height": {"type": "integer", "minimum": 0},
                        "multiple": {"type": "integer", "minimum": 0, "description": "Width and height rounded up to a multiple of it (Mask R-CNN: 32); 0: none."},
                        "value": {"type": "number", "description": "Value of the padding (after normalisation)."}
                    }
                },
                "quantization": {
                    "type": "object",
                    "description": "For a u8 or i8 element: q = round(v / scale) + zero_point.",
                    "properties": {"scale": {"type": "number"}, "zero_point": {"type": "integer"}}
                }
            },
            "required": ["input", "element", "layout", "channels"]
        })
    }

    /// The width of a `height` resize of a `w × h` image.
    fn height_width(&self, w: u32, h: u32) -> u32 {
        let r = f64::from(self.resize.height) * (f64::from(w) / f64::from(h));
        let width = match self.resize.rounding.as_str() {
            "floor" => r.floor(),
            "ceil" => r.ceil(),
            "ceil_up_to_pad" => {
                let limit = r
                    .floor()
                    .max(f64::from(self.pad.as_ref().map_or(0, |p| p.min_width)));
                r.ceil().min(limit)
            }
            _ => r.round(),
        };
        (width as u32).clamp(1, 16_384)
    }

    /// The image the model sees: cropped and resized, with the mapping to
    /// the source in its spatial metadata.
    pub fn image(&self, image: &Image, cancel: &CancellationToken) -> Result<Image, NodeError> {
        let mut image = image.clone();
        if self.crop == "center_square" {
            let side = image.width().min(image.height());
            let dx = -i64::from((image.width() - side) / 2);
            let dy = -i64::from((image.height() - side) / 2);
            image = place_on_canvas(&image, side, side, dx, dy, 0.0)?;
        }
        let (w, h) = (image.width(), image.height());
        let scaled = |nw: u32, nh: u32| -> Result<Image, NodeError> {
            if nw == w && nh == h {
                return Ok(image.clone());
            }
            let map = Affine2::scaling(f64::from(w) / f64::from(nw), f64::from(h) / f64::from(nh));
            resample(&image, nw, nh, &map, self.resize.interpolation, cancel)
        };
        match self.resize.mode.as_str() {
            "stretch" => scaled(self.resize.width, self.resize.height),
            "height" => scaled(self.height_width(w, h), self.resize.height),
            "letterbox" => Ok(letterbox(
                &image,
                self.resize.width,
                self.resize.height,
                self.resize.fill,
                self.resize.interpolation,
                cancel,
            )?
            .0),
            _ => Ok(image),
        }
    }

    /// The input tensor of `image` (already [`Preprocessing::image`]).
    pub fn tensor(&self, image: &Image) -> Result<Tensor, NodeError> {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let c = if self.channels == "gray" { 1 } else { 3 };
        let format = image.format();
        if c == 3 && format.is_8bit() && self.element == ElementType::F32 {
            return self.placed(image, HostData::from(self.colours(image)));
        }
        let mut planes = vec![0f64; c * w * h];
        for y in 0..h {
            for x in 0..w {
                let rgb = pixel(image, format, x, y)?;
                let at = y * w + x;
                if c == 1 {
                    planes[at] = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
                } else {
                    for (k, slot) in [0usize, 1, 2].iter().enumerate() {
                        let source = if self.channels == "bgr" {
                            2 - slot
                        } else {
                            *slot
                        };
                        planes[k * w * h + at] = rgb[source];
                    }
                }
            }
        }
        for k in 0..c {
            let mean = self.mean[k.min(self.mean.len() - 1)];
            let std = self.std[k.min(self.std.len() - 1)];
            for v in &mut planes[k * w * h..(k + 1) * w * h] {
                *v = (*v * self.scale - mean) / std;
            }
        }
        let (pw, ph, value) = self.padded(w, h);
        let channel_last = matches!(self.layout.as_str(), "nhwc" | "hwc");
        let mut values = vec![value; c * pw * ph];
        for k in 0..c {
            for y in 0..h {
                for x in 0..w {
                    let at = if channel_last {
                        (y * pw + x) * c + k
                    } else {
                        (k * ph + y) * pw + x
                    };
                    values[at] = planes[k * w * h + y * w + x];
                }
            }
        }
        let data = match (self.element, self.quantization) {
            (ElementType::U8, q) | (ElementType::I8, q) => {
                let (scale, zero) = q.unwrap_or((1.0, 0));
                let (lo, hi) = if self.element == ElementType::U8 {
                    (0.0, 255.0)
                } else {
                    (-128.0, 127.0)
                };
                let quantised = values
                    .iter()
                    .map(|v| ((v / scale).round() + zero as f64).clamp(lo, hi));
                if self.element == ElementType::U8 {
                    HostData::U8(Arc::new(quantised.map(|v| v as u8).collect()))
                } else {
                    HostData::I8(Arc::new(quantised.map(|v| v as i8).collect()))
                }
            }
            _ => HostData::F32(Arc::new(values.iter().map(|v| *v as f32).collect())),
        };
        self.placed(image, data)
    }

    /// The 32-bit values of an 8-bit image as three colour channels. Each of
    /// the 256 levels of a channel is normalised once.
    fn colours(&self, image: &Image) -> Vec<f32> {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let (pw, ph, padding) = self.padded(w, h);
        let source = |k: usize| match image.format() {
            PixelFormat::Gray8 => 0,
            _ if self.channels == "bgr" => 2 - k,
            _ => k,
        };
        let levels: Vec<[f32; 256]> = (0..3)
            .map(|k| {
                let mean = self.mean[k.min(self.mean.len() - 1)];
                let std = self.std[k.min(self.std.len() - 1)];
                std::array::from_fn(|p| ((p as f64 * self.scale - mean) / std) as f32)
            })
            .collect();
        let bpp = image.format().bytes_per_pixel();
        let channel_last = matches!(self.layout.as_str(), "nhwc" | "hwc");
        let mut values = vec![padding as f32; 3 * pw * ph];
        for y in 0..h {
            let row = &image.row(y)[..w * bpp];
            if channel_last {
                let line = &mut values[y * pw * 3..][..w * 3];
                for (out, pixel) in line.chunks_exact_mut(3).zip(row.chunks_exact(bpp)) {
                    for (k, out) in out.iter_mut().enumerate() {
                        *out = levels[k][usize::from(pixel[source(k)])];
                    }
                }
            } else {
                for (k, levels) in levels.iter().enumerate() {
                    let from = source(k);
                    let line = &mut values[(k * ph + y) * pw..][..w];
                    for (out, pixel) in line.iter_mut().zip(row.chunks_exact(bpp)) {
                        *out = levels[usize::from(pixel[from])];
                    }
                }
            }
        }
        values
    }

    /// Width and height with the padding, and its value.
    fn padded(&self, w: usize, h: usize) -> (usize, usize, f64) {
        self.pad.as_ref().map_or((w, h, 0.0), |p| {
            let (pw, ph) = p.padded(w, h);
            (pw, ph, p.value)
        })
    }

    /// The values as the tensor of `image`, with its way back to the source.
    fn placed(&self, image: &Image, data: HostData) -> Result<Tensor, NodeError> {
        let c = if self.channels == "gray" { 1 } else { 3 };
        let (pw, ph, _) = self.padded(image.width() as usize, image.height() as usize);
        let channel_last = matches!(self.layout.as_str(), "nhwc" | "hwc");
        let mut shape = if channel_last {
            vec![ph, pw, c]
        } else {
            vec![c, ph, pw]
        };
        let batch = self.layout.starts_with('n');
        if batch {
            shape.insert(0, 1);
        }
        let mut tensor =
            Tensor::from_host(&shape, data).map_err(|e| NodeError::invalid_input(e.to_string()))?;
        if let Some((scale, zero)) = self.quantization {
            tensor = tensor
                .with_quantization(Quantization {
                    scales: vec![scale],
                    zero_points: vec![zero],
                    axis: None,
                })
                .map_err(|e| NodeError::invalid_input(e.to_string()))?;
        }
        let (height_axis, width_axis) = match (batch, channel_last) {
            (true, false) => (2, 3),
            (true, true) => (1, 2),
            (false, false) => (1, 2),
            (false, true) => (0, 1),
        };
        tensor
            .with_placement(TensorPlacement {
                spatial: image.spatial().clone(),
                source: Some(image.source()),
                height_axis,
                width_axis,
            })
            .map_err(|e| NodeError::invalid_input(e.to_string()))
    }
}

/// The red, green and blue values (0–255 scale) of a pixel.
fn pixel(image: &Image, format: PixelFormat, x: usize, y: usize) -> Result<[f64; 3], NodeError> {
    let row = image.row(y);
    Ok(match format {
        PixelFormat::Gray8 => [f64::from(row[x]); 3],
        PixelFormat::Rgb8 => [
            f64::from(row[3 * x]),
            f64::from(row[3 * x + 1]),
            f64::from(row[3 * x + 2]),
        ],
        PixelFormat::Rgba8 => [
            f64::from(row[4 * x]),
            f64::from(row[4 * x + 1]),
            f64::from(row[4 * x + 2]),
        ],
        PixelFormat::Gray16 | PixelFormat::Gray32F => {
            [image.scalar_at(x as u32, y as u32).unwrap_or(0.0); 3]
        }
        PixelFormat::Gray32S => {
            return Err(NodeError::invalid_input(
                "a gray32s image (a label map) is not a model input image",
            )
            .with_code("unsupported-format"));
        }
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn rgb(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Image {
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                data.extend_from_slice(&f(x, y));
            }
        }
        Image::from_vec(w, h, PixelFormat::Rgb8, data).unwrap()
    }

    fn values(t: &Tensor) -> Vec<f32> {
        match t.host_data().unwrap() {
            HostData::F32(v) => v.to_vec(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn nothing_is_assumed_and_bad_fields_are_refused() {
        assert_eq!(Preprocessing::parse(&json!({})).unwrap(), None);
        for (spec, part) in [
            (
                json!({"element": "f32", "layout": "nchw", "channels": "rgb"}),
                "input",
            ),
            (
                json!({"input": "x", "layout": "nchw", "channels": "rgb"}),
                "element",
            ),
            (
                json!({"input": "x", "element": "f32", "layout": "nchw", "channels": "rgb", "colour": 1}),
                "colour",
            ),
            (
                json!({"input": "x", "element": "f32", "layout": "nchw", "channels": "rgb", "std": [1, 0, 1]}),
                "divides",
            ),
            (
                json!({"input": "x", "element": "f32", "layout": "nchw", "channels": "rgb", "mean": [1, 2]}),
                "2 values",
            ),
            (
                json!({"input": "x", "element": "f32", "layout": "nchw", "channels": "rgb", "resize": {"mode": "stretch", "width": 4, "interpolation": "area"}}),
                "width",
            ),
            (
                json!({"input": "x", "element": "f32", "layout": "nchw", "channels": "rgb", "quantization": {"scale": 1}}),
                "f32",
            ),
        ] {
            let e = Preprocessing::parse(&spec).unwrap_err();
            assert_eq!(e.code.as_deref(), Some("invalid-preprocessing"));
            assert!(e.message.contains(part), "{part}: {}", e.message);
        }
    }

    #[test]
    fn caffe_bgr_and_imagenet_rgb_are_what_the_file_says() {
        let image = rgb(
            2,
            1,
            |x, _| if x == 0 { [10, 20, 30] } else { [200, 100, 50] },
        );
        let caffe = Preprocessing::parse(&json!({
            "input": "data_0", "element": "f32", "layout": "nchw", "channels": "bgr",
            "mean": [104, 117, 123]
        }))
        .unwrap()
        .unwrap();
        let t = caffe.tensor(&image).unwrap();
        assert_eq!(t.shape(), [1, 3, 1, 2]);
        // B G R planes: 30-104, 50-104 | 20-117, 100-117 | 10-123, 200-123.
        assert_eq!(values(&t), [-74.0, -54.0, -97.0, -17.0, -113.0, 77.0]);
        let imagenet = Preprocessing::parse(&json!({
            "input": "x", "element": "f32", "layout": "nhwc", "channels": "rgb",
            "scale": 1.0 / 255.0, "mean": [0.5], "std": [0.5]
        }))
        .unwrap()
        .unwrap();
        let t = imagenet.tensor(&image).unwrap();
        assert_eq!(t.shape(), [1, 1, 2, 3]);
        let v = values(&t);
        assert!(
            (v[0] - (10.0 / 255.0 - 0.5) / 0.5).abs() < 1e-6
                && (v[5] - (50.0 / 255.0 - 0.5) / 0.5).abs() < 1e-6
        );
    }

    #[test]
    fn crop_resize_and_letterbox_keep_the_way_back_to_the_source() {
        let cancel = CancellationToken::new();
        let image = rgb(8, 4, |x, y| [(x * 30) as u8, (y * 60) as u8, 0]);
        let p = Preprocessing::parse(&json!({
            "input": "x", "element": "f32", "layout": "nchw", "channels": "rgb",
            "crop": "center_square", "resize": {"mode": "stretch", "width": 2, "height": 2, "interpolation": "area"}
        }))
        .unwrap()
        .unwrap();
        let small = p.image(&image, &cancel).unwrap();
        assert_eq!((small.width(), small.height()), (2, 2));
        // The crop starts at x = 2; each result pixel covers 2 × 2 source pixels.
        assert_eq!(small.spatial().pixel_to_frame(0.0, 0.0), (2.0, 0.0));
        assert_eq!(small.spatial().pixel_to_frame(2.0, 2.0), (6.0, 4.0));
        assert_eq!(small.row(0)[0], 75); // mean of x = 2, 3 → 60, 90
        let boxed = Preprocessing::parse(&json!({
            "input": "x", "element": "u8", "layout": "nhwc", "channels": "rgb",
            "resize": {"mode": "letterbox", "width": 4, "height": 4, "fill": 114, "interpolation": "bilinear"}
        }))
        .unwrap()
        .unwrap();
        let out = boxed.image(&image, &cancel).unwrap();
        // 8 × 4 → 4 × 2 content, one row of margin above.
        assert_eq!(out.spatial().pixel_to_frame(0.0, 1.0), (0.0, 0.0));
        assert_eq!(out.row(0)[0], 114);
        let t = boxed.tensor(&out).unwrap();
        assert_eq!(
            (t.element(), t.shape()),
            (ElementType::U8, &[1usize, 4, 4, 3][..])
        );
    }

    #[test]
    fn padding_to_a_multiple_keeps_pixels_where_they_are() {
        let cancel = CancellationToken::new();
        // Mask R-CNN's convention: short side to a height, width floored,
        // BGR minus the mean, [3, H, W] without a batch, padded with 0 to
        // a multiple of the stride (here 4 instead of 32).
        let p = Preprocessing::parse(&json!({
            "input": "image", "element": "f32", "layout": "chw", "channels": "bgr",
            "resize": {"mode": "height", "height": 3, "interpolation": "nearest", "rounding": "floor"},
            "scale": 1.0, "mean": [10.0, 20.0, 30.0], "std": [1.0, 1.0, 1.0],
            "pad": {"multiple": 4, "value": 0}
        }))
        .unwrap()
        .unwrap();
        assert_eq!(p.pad.as_ref().unwrap().padded(5, 3), (8, 4));
        assert_eq!(p.pad.as_ref().unwrap().padded(8, 4), (8, 4));
        // 10 × 6 → 3 · 10/6 = 5 wide, 3 high.
        let image = Image::from_vec(10, 6, PixelFormat::Rgb8, vec![100; 10 * 6 * 3]).unwrap();
        let out = p.image(&image, &cancel).unwrap();
        assert_eq!((out.width(), out.height()), (5, 3));
        let t = p.tensor(&out).unwrap();
        assert_eq!(t.shape(), &[3usize, 4, 8][..]);
        let v: Vec<f64> = t
            .head(t.len())
            .unwrap()
            .into_iter()
            .map(ov_core::Element::as_f64)
            .collect();
        // Channel 0 is blue: 100 − 10; the pixel (4, 2) is kept, (5, 2) and row 3 are padding.
        assert_eq!(v[2 * 8 + 4], 90.0);
        assert_eq!(v[2 * 8 + 5], 0.0);
        assert_eq!(v[3 * 8], 0.0);
        assert_eq!(v[4 * 8 * 2 + 2 * 8 + 4], 70.0);
    }

    #[test]
    fn paddleocr_height_resize_rounds_and_pads_as_paddle_does() {
        let cancel = CancellationToken::new();
        let p = Preprocessing::parse(&json!({
            "input": "x", "element": "f32", "layout": "nchw", "channels": "bgr",
            "resize": {"mode": "height", "height": 48, "interpolation": "bilinear", "rounding": "ceil_up_to_pad"},
            "scale": 1.0 / 255.0, "mean": [0.5], "std": [0.5],
            "pad": {"min_width": 320, "value": 0}
        }))
        .unwrap()
        .unwrap();
        // 100 × 30: 48 · 100/30 = 160 exactly → 160, padded to 320.
        assert_eq!(p.height_width(100, 30), 160);
        // 101 × 30: 161.6 → ceil 162 (below 320).
        assert_eq!(p.height_width(101, 30), 162);
        // 1001 × 30: 1601.6 → floor 1601 (above 320).
        assert_eq!(p.height_width(1001, 30), 1601);
        let image = rgb(101, 30, |_, _| [255, 255, 255]);
        let t = p.tensor(&p.image(&image, &cancel).unwrap()).unwrap();
        assert_eq!(t.shape(), [1, 3, 48, 320]);
        let v = values(&t);
        assert_eq!((v[0], v[161], v[162], v[319]), (1.0, 1.0, 0.0, 0.0));
    }

    #[test]
    fn integer_inputs_are_quantised_with_the_recorded_parameters() {
        let p = Preprocessing::parse(&json!({
            "input": "x", "element": "i8", "layout": "chw", "channels": "gray",
            "scale": 1.0 / 255.0, "quantization": {"scale": 1.0 / 127.0, "zero_point": 0}
        }))
        .unwrap()
        .unwrap();
        let t = p
            .tensor(&rgb(
                2,
                1,
                |x, _| if x == 0 { [0, 0, 0] } else { [255, 255, 255] },
            ))
            .unwrap();
        assert_eq!(t.shape(), [1, 1, 2]);
        assert_eq!(
            t.quantization().map(|q| q.zero_points.clone()),
            Some(vec![0])
        );
        match t.host_data().unwrap() {
            HostData::I8(v) => assert_eq!(*v, vec![0, 127]),
            other => panic!("{other:?}"),
        }
    }
}
