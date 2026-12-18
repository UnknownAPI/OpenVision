//! Prepared data (ADR 0070): pictures exactly as the model will see them in
//! an inspection, made by the same code (`ai.preprocess`), and annotations
//! in the pixels of those pictures.
//!
//! The choice of samples is [`Dataset::select_training`]: it refuses locked
//! partitions before anything is read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ov_ai::preprocess::Preprocessing;
use ov_core::data::{Annotation, ClassRole, DataError, Geometry, ImageRef, Sample, Shapes};
use ov_core::imaging::place_on_canvas;
use ov_core::mapping::invert3;
use ov_core::training::{
    Normalization, PREPARED_FILE, PREPARED_FORMAT, PREPARED_VERSION, PreparedClass, PreparedData,
    PreparedObject, PreparedParts, PreparedSample, PreparedSet, TrainingTask,
};
use ov_core::{CancellationToken, Image, ImageSpatial, Mask, PixelFormat, Registry, Tensor};
use ov_data::{
    Author, DataChoice, Dataset, Result, SelectedData, TrainingContract, Variation, Watch,
    decode_image, digest, encode_png, error, landmarks_of, parallel, pretty, read, read_json,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

/// The input of every exported model that takes the picture.
pub const INPUT: &str = "image";
/// The value of pixels that do not count.
const IGNORE: u8 = 255;
const FILES: &str = "files.json";

/// How a picture is brought to the size of the model.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Keeps the proportions; the rest is filled.
    #[default]
    Letterbox,
    /// Width and height change independently.
    Stretch,
    /// The centre square, then the size of the model.
    CentreSquare,
    /// The height of the model, and the width that follows: lines of text.
    Height,
}

/// What the model gets to see of a sample.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Picture {
    /// The architecture's usual size when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub height: Option<u32>,
    /// `height` for text and `letterbox` for everything else when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fit: Option<Fit>,
    /// The role of the image of samples with several; the first one when
    /// left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub image: Option<String>,
}

/// Everything prepared data depends on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    pub choice: DataChoice,
    /// Width and height.
    pub size: [u32; 2],
    pub fit: Fit,
    pub image: Option<String>,
    pub normalization: Normalization,
    /// What a reader knows already; empty: what the training data has.
    pub characters: Vec<String>,
}

impl Plan {
    /// The `preprocessing` of the model resource: what an inspection does
    /// with a picture is what was done here.
    pub fn preprocessing(&self) -> Json {
        as_spec(self.size, self.fit, &self.normalization)
    }

    fn parsed(&self) -> Result<Preprocessing> {
        parse(&self.preprocessing())
    }
}

/// What turns a prepared picture, which has its final size, into numbers.
pub(crate) fn as_prepared(about: &PreparedSet) -> Result<Preprocessing> {
    let fit = match about.task {
        TrainingTask::Text => Fit::Height,
        _ => Fit::Stretch,
    };
    parse(&as_spec(about.size, fit, &about.normalization))
}

fn parse(spec: &Json) -> Result<Preprocessing> {
    Preprocessing::parse(spec)
        .map_err(|e| DataError::new("invalid-parameter", e.message))?
        .ok_or_else(|| DataError::new("internal", "no preprocessing"))
}

fn as_spec(size: [u32; 2], fit: Fit, n: &Normalization) -> Json {
    let mode = match fit {
        Fit::Letterbox => "letterbox",
        Fit::Height => "height",
        Fit::Stretch | Fit::CentreSquare => "stretch",
    };
    let mut resize = json!({"mode": mode, "height": size[1], "interpolation": "area"});
    if fit != Fit::Height {
        resize["width"] = size[0].into();
    }
    let mut spec = json!({
        "input": INPUT, "element": "f32", "layout": "nchw", "channels": n.channels,
        "resize": resize, "scale": n.scale, "mean": n.mean, "std": n.std,
    });
    if fit == Fit::CentreSquare {
        spec["crop"] = "center_square".into();
    }
    if fit == Fit::Height && n.min_width > 0 {
        spec["pad"] = json!({"min_width": n.min_width, "value": n.pad});
    }
    spec
}

/// A prepared folder.
pub struct Prepared {
    folder: PathBuf,
    about: PreparedSet,
    preprocessing: Preprocessing,
    /// SHA-256 over the list of its files.
    pub checksum: String,
    pub contract: TrainingContract,
    /// Whether an earlier experiment had prepared the same.
    pub reused: bool,
}

impl PreparedData for Prepared {
    fn folder(&self) -> &Path {
        &self.folder
    }

    fn about(&self) -> &PreparedSet {
        &self.about
    }

    fn picture(&self, path: &str) -> Result<Image> {
        let known = |s: &PreparedSample| {
            s.image == path || s.mask == path || s.objects.iter().any(|o| o.mask == path)
        };
        let parts = &self.about.parts;
        if !parts.training.iter().chain(&parts.validation).any(known) {
            return error("file-missing", format!("there is no prepared `{path}`"));
        }
        decode_image(&read(&self.folder.join(path))?, path)
    }

    fn tensor(&self, sample: &PreparedSample) -> Result<Tensor> {
        (self.preprocessing.tensor(&self.picture(&sample.image)?))
            .map_err(|e| DataError::new("preprocessing-failed", e.message))
    }
}

/// Written files and their checksums.
type Written = BTreeMap<String, String>;

struct Maker<'a> {
    plan: &'a Plan,
    preprocessing: Preprocessing,
    data: &'a SelectedData,
    registry: &'a Registry,
    folder: &'a Path,
    /// Class ids by number.
    classes: Vec<String>,
    points: Vec<String>,
    characters: BTreeSet<String>,
}

/// One sample as it is prepared, or why it is not.
enum Outcome {
    Made(Vec<PreparedSample>, Written, Vec<&'static str>),
    Left(&'static str),
}

impl Maker<'_> {
    fn task(&self) -> TrainingTask {
        self.plan.choice.task
    }

    fn class(&self, id: &str) -> Option<u32> {
        (self.classes.iter().position(|c| c == id)).map(|i| i as u32)
    }

    fn image_of<'s>(&self, sample: &'s Sample) -> Option<&'s ImageRef> {
        match &self.plan.image {
            Some(role) => sample.images.iter().find(|i| &i.role == role),
            None => sample.images.first(),
        }
    }

    /// The sample a variation was made of.
    fn origin(&self, sample: &Sample) -> Option<String> {
        let of = sample.derived.as_ref()?;
        (self.data.files.contains_key(&sample.id)).then(|| of.from.to_string())
    }

    fn write(&self, path: String, image: &Image, written: &mut Written) -> Result<String> {
        let bytes = encode_png(image)?;
        let file = self.folder.join(&path);
        std::fs::write(&file, &bytes)
            .map_err(|e| DataError::new("io", format!("cannot write `{}`: {e}", file.display())))?;
        written.insert(path.clone(), digest(&bytes));
        Ok(path)
    }

    /// A sample without anything on it yet.
    fn bare(
        &self,
        id: String,
        path: String,
        seen: &Image,
        written: &mut Written,
    ) -> Result<PreparedSample> {
        let grey = self.plan.normalization.channels == "gray";
        Ok(PreparedSample {
            id,
            of: None,
            image: self.write(path, &plain(seen, grey)?, written)?,
            size: [seen.height(), seen.width()],
            labels: Vec::new(),
            objects: Vec::new(),
            mask: String::new(),
            text: String::new(),
            normal: true,
            weight: 1.0,
        })
    }

    fn make(&self, name: &str, sample: &Sample) -> Result<Outcome> {
        use TrainingTask as T;
        let Some(image) = self.image_of(sample) else {
            return Ok(Outcome::Left("no-image"));
        };
        let pixels = match self.data.files.get(&sample.id) {
            Some(bytes) => decode_image(bytes, sample.id.as_str())?,
            None => self.data.snapshot.reader().pixels(image)?,
        };
        let first = sample.images.first().map(|i| i.role.as_str());
        let mine: Vec<&Annotation> = (sample.annotations.iter())
            .filter(|a| match &a.image {
                Some(role) => role == &image.role,
                None => a.geometry.is_none() || first == Some(image.role.as_str()),
            })
            .collect();
        if self.task() == T::Text {
            return self.lines(name, sample, &pixels, &mine);
        }
        let (mut written, mut notes) = (Written::new(), Vec::new());
        let seen = self.see(&pixels)?;
        let path = format!("images/{name}.png");
        let mut s = self.bare(sample.id.to_string(), path, &seen, &mut written)?;
        s.of = self.origin(sample);
        s.weight = self.weight(&mine);
        match self.task() {
            T::Classification | T::MultiLabel | T::Embedding => {
                let labels: BTreeSet<u32> =
                    mine.iter().filter_map(|a| self.class(&a.class)).collect();
                if self.task() != T::MultiLabel && labels.len() != 1 {
                    return Ok(Outcome::Left("several-classes"));
                }
                s.labels = labels.into_iter().collect();
            }
            T::Anomaly => {
                let schema = &self.data.contract.schema;
                s.normal = mine.iter().all(|a| {
                    schema.class(&a.class).is_none_or(|c| {
                        c.role == ClassRole::Ignore
                            || (c.role == ClassRole::Label
                                && c.acceptance == ov_core::data::Acceptance::Accept)
                    })
                });
                let shapes = self.carried(&mine, &seen)?;
                if !shapes.is_empty() {
                    s.mask = self.label_map(name, &shapes, &seen, &mut written)?;
                }
            }
            T::SemanticSegmentation => {
                let shapes = self.carried(&mine, &seen)?;
                s.mask = self.label_map(name, &shapes, &seen, &mut written)?;
            }
            T::Detection | T::InstanceSegmentation => {
                for a in self.carried(&mine, &seen)? {
                    let (Some(class), Some(g)) = (self.class(&a.class), &a.geometry) else {
                        continue;
                    };
                    let mut object = PreparedObject {
                        class,
                        r#box: Some(self.shape(|s| s.bounds(g))?),
                        ..Default::default()
                    };
                    if self.task() == T::InstanceSegmentation {
                        let mask = self.shape(|s| s.mask(g, seen.width(), seen.height()))?;
                        if mask.is_empty() {
                            notes.push("no-area");
                            continue;
                        }
                        let path = format!("masks/{name}-{}.png", s.objects.len());
                        object.mask = self.write(path, &raster(&mask)?, &mut written)?;
                    }
                    s.objects.push(object);
                }
            }
            T::RotatedDetection | T::Pose => {
                for a in &mine {
                    let (Some(class), Some(g)) = (self.class(&a.class), &a.geometry) else {
                        continue;
                    };
                    match self.turned(g, &seen)? {
                        Some(rotated) => s.objects.push(PreparedObject {
                            class,
                            rotated: Some(rotated),
                            ..Default::default()
                        }),
                        None => notes.push("no-direction"),
                    }
                }
            }
            T::Keypoints => {
                let mut found = (mine.iter())
                    .filter_map(|a| Some((self.class(&a.class)?, a.geometry.as_ref()?)));
                let (Some((class, g)), None) = (found.next(), found.next()) else {
                    return Ok(Outcome::Left("not-one-thing"));
                };
                s.objects.push(PreparedObject {
                    class,
                    points: self.places(g, &seen),
                    ..Default::default()
                });
            }
            T::Text => {}
        }
        Ok(Outcome::Made(vec![s], written, notes))
    }

    /// The points of a skeleton in what the model sees, with 2 for one that
    /// is seen, 1 for one that is hidden and 0 for one that is not known.
    fn places(&self, geometry: &Geometry, seen: &Image) -> Vec<[f64; 3]> {
        let places = landmarks_of(geometry);
        let to = onto(seen);
        let (w, h) = (f64::from(seen.width()), f64::from(seen.height()));
        let place = |name: &String| {
            let (at, visible) = places.get(name)?;
            let [x, y] = apply(&to, *at);
            let inside = (0.0..=w).contains(&x) && (0.0..=h).contains(&y);
            inside.then_some([x, y, if *visible { 2.0 } else { 1.0 }])
        };
        (self.points.iter())
            .map(|p| place(p).unwrap_or([0.0; 3]))
            .collect()
    }

    /// Lines of text: the whole picture, or the box of every transcription.
    fn lines(
        &self,
        name: &str,
        sample: &Sample,
        pixels: &Image,
        annotations: &[&Annotation],
    ) -> Result<Outcome> {
        let (mut made, mut written, mut notes) = (Vec::new(), Written::new(), Vec::new());
        let origin = self.origin(sample);
        for (k, a) in annotations.iter().enumerate() {
            let Some(text) = a.text.as_ref().filter(|t| !t.unreadable) else {
                continue;
            };
            let known = |c: char| self.characters.contains(c.encode_utf8(&mut [0; 4]) as &str);
            if text.text.is_empty() || !text.text.chars().all(known) {
                notes.push("unknown-character");
                continue;
            }
            // A line is named after its annotation, in variations, too.
            let named = |sample: &str| match a.geometry {
                Some(_) => format!("{sample}/{}", a.id),
                None => sample.to_owned(),
            };
            let line = match &a.geometry {
                None => pixels.clone(),
                Some(g) => match cut(pixels, self.shape(|s| s.bounds(g))?)? {
                    Some(line) => line,
                    None => continue,
                },
            };
            let seen = self.see(&line)?;
            let path = format!("images/{name}-{k}.png");
            let mut s = self.bare(named(sample.id.as_str()), path, &seen, &mut written)?;
            s.of = origin.as_deref().map(named);
            s.text = text.text.clone();
            s.weight = self.weight(&[a]);
            made.push(s);
        }
        if made.is_empty() {
            return Ok(Outcome::Left("no-known-text"));
        }
        Ok(Outcome::Made(made, written, notes))
    }

    /// What the model sees of a picture, whatever the picture says about
    /// its own place.
    fn see(&self, pixels: &Image) -> Result<Image> {
        let image = pixels.clone().with_spatial(ImageSpatial::default());
        (self.preprocessing.image(&image, &CancellationToken::new()))
            .map_err(|e| DataError::new("preprocessing-failed", e.message))
    }

    fn weight(&self, annotations: &[&Annotation]) -> f64 {
        match self.plan.choice.trust.weak {
            Some(w) if annotations.iter().any(|a| !a.is_truth()) => w.weight,
            _ => 1.0,
        }
    }

    fn shape<T>(
        &self,
        of: impl FnOnce(&Shapes<'_>) -> std::result::Result<T, String>,
    ) -> Result<T> {
        of(&Shapes::new(self.registry)).map_err(|e| DataError::new("invalid-geometry", e))
    }

    /// Annotations with a place, in the pixels of what the model sees.
    fn carried(&self, annotations: &[&Annotation], seen: &Image) -> Result<Vec<Annotation>> {
        let with: Vec<Annotation> = (annotations.iter())
            .filter(|a| a.geometry.is_some())
            .map(|a| Annotation {
                // Nothing is measured or read here.
                measurement: None,
                text: None,
                ..(*a).clone()
            })
            .collect();
        let to = onto(seen);
        let varied = Variation {
            steps: Vec::new(),
            matrix: Some([to[0], to[1], to[2], to[3], to[4], to[5], 0.0, 0.0, 1.0]),
            hidden: Vec::new(),
            width: seen.width(),
            height: seen.height(),
        }
        .annotations(Shapes::new(self.registry), &self.data.schema, &with, 0.25)?;
        Ok(varied.annotations)
    }

    /// The number of the class of every pixel plus one; later ones lie over
    /// earlier ones, and what does not count over all.
    fn label_map(
        &self,
        name: &str,
        annotations: &[Annotation],
        seen: &Image,
        written: &mut Written,
    ) -> Result<String> {
        let (w, h) = (seen.width(), seen.height());
        let mut pixels = vec![0u8; w as usize * h as usize];
        let (counting, ignored): (Vec<&Annotation>, Vec<&Annotation>) =
            (annotations.iter()).partition(|a| self.class(&a.class).is_some());
        for a in counting.into_iter().chain(ignored) {
            let Some(g) = &a.geometry else { continue };
            let value = self.class(&a.class).map_or(IGNORE, |c| c as u8 + 1);
            self.shape(|s| s.mask(g, w, h))?.paint(&mut pixels, value);
        }
        let image = Image::from_vec(w, h, PixelFormat::Gray8, pixels)
            .map_err(|e| DataError::new("internal", e.to_string()))?;
        self.write(format!("masks/{name}.png"), &image, written)
    }

    /// Centre, width, height and direction of a turned rectangle in what
    /// the model sees. Other closed shapes get the smallest rectangle
    /// around them, whose direction is that of its longer side; a pose has
    /// to have a direction of its own.
    fn turned(&self, geometry: &Geometry, seen: &Image) -> Result<Option<[f64; 5]>> {
        let outlines = self.shape(|s| s.outlines(geometry))?;
        let to = onto(seen);
        let points: Vec<[f64; 2]> = outlines.iter().flatten().map(|p| apply(&to, *p)).collect();
        let corners = match (geometry.ty.as_str(), points.as_slice()) {
            ("std.rotated_rectangle", [a, b, c, d, ..]) => Some([*a, *b, *c, *d]),
            _ if self.task() == TrainingTask::Pose => None,
            ("std.rectangle", [a, b, c, d, ..]) => Some([*a, *b, *c, *d]),
            _ => smallest_rectangle(&points),
        };
        let Some([a, b, c, d]) = corners else {
            return Ok(None);
        };
        let axis = [b[0] - a[0], b[1] - a[1]];
        let width = axis[0].hypot(axis[1]);
        let area = (axis[0] * (d[1] - a[1]) - axis[1] * (d[0] - a[0])).abs();
        let middle = |i: usize| (a[i] + b[i] + c[i] + d[i]) / 4.0;
        let (x, y) = (middle(0), middle(1));
        let inside = (0.0..f64::from(seen.width())).contains(&x)
            && (0.0..f64::from(seen.height())).contains(&y);
        let sound = width > 0.0 && area > 0.0 && inside;
        Ok(sound.then(|| [x, y, width, area / width, axis[1].atan2(axis[0])]))
    }
}

/// From the pixels of the source to those of what was made from it: the
/// first two rows of a matrix.
fn onto(seen: &Image) -> [f64; 6] {
    let m = &seen.spatial().to_source;
    let inverse = invert3(&[m.a, m.b, m.tx, m.c, m.d, m.ty, 0.0, 0.0, 1.0]);
    let i = inverse.unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    [i[0], i[1], i[2], i[3], i[4], i[5]]
}

fn apply(m: &[f64; 6], [x, y]: [f64; 2]) -> [f64; 2] {
    [m[0] * x + m[1] * y + m[2], m[3] * x + m[4] * y + m[5]]
}

/// The smallest rectangle around points: one of its sides lies on a side
/// of their convex hull. Its first side is the longer one.
fn smallest_rectangle(points: &[[f64; 2]]) -> Option<[[f64; 2]; 4]> {
    let hull = convex_hull(points);
    let mut best: Option<(f64, [[f64; 2]; 4])> = None;
    for (i, a) in hull.iter().enumerate() {
        let b = hull[(i + 1) % hull.len()];
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length <= 0.0 {
            continue;
        }
        let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let v = [-u[1], u[0]];
        let range = |v: [f64; 2]| {
            let along = hull.iter().map(|p| p[0] * v[0] + p[1] * v[1]);
            along.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), t| {
                (low.min(t), high.max(t))
            })
        };
        let ((s0, s1), (t0, t1)) = (range(u), range(v));
        let area = (s1 - s0) * (t1 - t0);
        if best.as_ref().is_some_and(|(least, _)| *least <= area) {
            continue;
        }
        let at = |s: f64, t: f64| [s * u[0] + t * v[0], s * u[1] + t * v[1]];
        let all = [at(s0, t0), at(s1, t0), at(s1, t1), at(s0, t1)];
        let turned = [all[1], all[2], all[3], all[0]];
        best = Some((area, if s1 - s0 >= t1 - t0 { all } else { turned }));
    }
    best.filter(|(area, _)| *area > 1e-9)
        .map(|(_, corners)| corners)
}

/// Andrew's monotone chain.
fn convex_hull(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    fn half<'a>(points: impl Iterator<Item = &'a [f64; 2]>) -> Vec<[f64; 2]> {
        let mut chain: Vec<[f64; 2]> = Vec::new();
        for c in points {
            while let [.., a, b] = chain.as_slice() {
                if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0 {
                    break;
                }
                chain.pop();
            }
            chain.push(*c);
        }
        chain.pop();
        chain
    }
    let mut p = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let mut hull = half(p.iter());
    hull.extend(half(p.iter().rev()));
    hull
}

/// The pixels under a box, on whole pixels.
fn cut(image: &Image, [x0, y0, x1, y1]: [f64; 4]) -> Result<Option<Image>> {
    let side = |low: f64, high: f64, most: u32| {
        let low = low.floor().max(0.0) as u32;
        (low, (high.ceil().min(f64::from(most)) as u32).max(low))
    };
    let ((l, r), (t, b)) = (side(x0, x1, image.width()), side(y0, y1, image.height()));
    if l >= r || t >= b {
        return Ok(None);
    }
    place_on_canvas(image, r - l, b - t, -i64::from(l), -i64::from(t), 0.0)
        .map(Some)
        .map_err(|e| DataError::new("preprocessing-failed", e.message))
}

fn raster(mask: &Mask) -> Result<Image> {
    mask.to_image(255)
        .map_err(|e| DataError::new("internal", e.to_string()))
}

/// The picture as the file a worker reads: grey for a model of grey
/// pictures, RGB for the others.
fn plain(image: &Image, grey: bool) -> Result<Image> {
    let (w, h) = (image.width(), image.height());
    let n = match image.format() {
        PixelFormat::Gray8 if grey => return Ok(image.clone()),
        PixelFormat::Rgb8 if !grey => return Ok(image.clone()),
        PixelFormat::Gray8 => 1,
        PixelFormat::Rgb8 => 3,
        PixelFormat::Rgba8 => 4,
        other => {
            return error(
                "unsupported-image",
                format!("a model is not trained with pictures of format {other:?}"),
            );
        }
    };
    let pixels = (0..h as usize).flat_map(|y| image.row(y).chunks_exact(n));
    let rgb = |p: &[u8]| {
        if n == 1 {
            [p[0]; 3]
        } else {
            [p[0], p[1], p[2]]
        }
    };
    let (format, bytes): (_, Vec<u8>) = if grey {
        let luma = |p: &[u8]| {
            let [r, g, b] = rgb(p).map(f64::from);
            (0.299 * r + 0.587 * g + 0.114 * b).round() as u8
        };
        (PixelFormat::Gray8, pixels.map(luma).collect())
    } else {
        (PixelFormat::Rgb8, pixels.flat_map(rgb).collect())
    };
    Image::from_vec(w, h, format, bytes).map_err(|e| DataError::new("internal", e.to_string()))
}

/// What is said about samples or annotations that were left out.
fn note(what: &str) -> &str {
    match what {
        "no-image" => "samples have no image of this role",
        "several-classes" => "samples do not have exactly one class",
        "not-one-thing" => "samples do not show exactly one thing with points",
        "no-known-text" => "samples have no text with characters the model knows",
        "unknown-character" => "lines have a character the model does not know",
        "no-direction" => "annotations have no direction or lie outside of the picture",
        "no-area" => "annotations cover no pixel",
        other => other,
    }
}

/// Writes prepared data into `<store>/<key>`, or finds it there. The
/// contract carries what was left out.
pub fn prepare(
    dataset: &Dataset,
    plan: &Plan,
    store: &Path,
    by: &Author,
    watch: &Watch<'_>,
) -> Result<(Prepared, SelectedData)> {
    let data = dataset.select_training(&plan.choice, by, watch)?;
    let key = digest(&pretty(&json!({
        "format": PREPARED_VERSION,
        // Counts changes of what is chosen for the same plan.
        "rules": 2,
        "dataset": data.contract.dataset,
        "plan": plan,
    }))?);
    let folder = store.join(&key[..16]);
    let contract = || data.contract.clone();
    if folder.join(PREPARED_FILE).is_file() {
        if let Ok(found) = open(&folder, plan, contract()) {
            return Ok((found, data));
        }
        // Somebody changed it: it is made again.
        remove(&folder)?;
    }
    let part = store.join(format!("{}.{}.partial", &key[..16], std::process::id()));
    remove(&part)?;
    if let Err(e) = make(dataset.registry(), plan, &data, &part, watch) {
        let _ = remove(&part);
        return Err(e);
    }
    std::fs::rename(&part, &folder)
        .map_err(|e| DataError::new("io", format!("cannot name `{}`: {e}", folder.display())))?;
    let mut prepared = open(&folder, plan, contract())?;
    prepared.reused = false;
    Ok((prepared, data))
}

pub(crate) fn remove(folder: &Path) -> Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            error("io", format!("cannot remove `{}`: {e}", folder.display()))
        }
        _ => Ok(()),
    }
}

/// Opens a prepared folder and checks every file against its checksum.
pub(crate) fn open(folder: &Path, plan: &Plan, mut contract: TrainingContract) -> Result<Prepared> {
    let list = read(&folder.join(FILES))?;
    let files: Files = read_json(&folder.join(FILES))?;
    for (path, sha256) in &files.files {
        if digest(&read(&folder.join(path))?) != *sha256 {
            return error("file-changed", format!("the prepared `{path}` was changed"));
        }
    }
    contract.warnings.extend(files.warnings);
    Ok(Prepared {
        about: read_json(&folder.join(PREPARED_FILE))?,
        preprocessing: plan.parsed()?,
        checksum: format!("sha256:{}", digest(&list)),
        contract,
        reused: true,
        folder: folder.to_path_buf(),
    })
}

#[derive(Serialize, Deserialize)]
struct Files {
    warnings: Vec<String>,
    files: Written,
}

/// The characters of the training texts, in their order.
fn characters_of(samples: &[Sample]) -> Vec<String> {
    let all: BTreeSet<char> = (samples.iter().flat_map(|s| &s.annotations))
        .filter_map(|a| a.text.as_ref())
        .filter(|t| !t.unreadable)
        .flat_map(|t| t.text.chars())
        .collect();
    all.into_iter().map(String::from).collect()
}

fn make(
    registry: &Registry,
    plan: &Plan,
    data: &SelectedData,
    folder: &Path,
    watch: &Watch<'_>,
) -> Result<()> {
    for sub in ["images", "masks"] {
        let place = folder.join(sub);
        std::fs::create_dir_all(&place).map_err(|e| {
            DataError::new("io", format!("cannot create `{}`: {e}", place.display()))
        })?;
    }
    let task = plan.choice.task;
    let mut classes: Vec<PreparedClass> = (data.contract.classes.iter())
        .map(|c| PreparedClass {
            id: c.id.clone(),
            name: c.name.clone(),
        })
        .collect();
    let mut points = Vec::new();
    if task == TrainingTask::Keypoints {
        let skeleton = |id: &str| data.schema.class(id).and_then(|c| c.skeleton.as_ref());
        classes.retain(|c| skeleton(&c.id).is_some());
        match (classes.first().and_then(|c| skeleton(&c.id)), classes.len()) {
            (Some(s), 1) => points = s.points.iter().map(|p| p.id.clone()).collect(),
            (None, _) => return error("nothing-to-learn", "no class has a skeleton"),
            _ => {
                return error(
                    "invalid-parameter",
                    "a keypoint model learns the points of one class: leave the others out",
                );
            }
        }
    }
    if classes.len() > 254 && task == TrainingTask::SemanticSegmentation {
        return error("invalid-parameter", "at most 254 classes are segmented");
    }
    let characters = match task {
        TrainingTask::Text if plan.characters.is_empty() => characters_of(&data.training),
        TrainingTask::Text => plan.characters.clone(),
        _ => Vec::new(),
    };
    let maker = Maker {
        plan,
        preprocessing: plan.parsed()?,
        data,
        registry,
        folder,
        classes: classes.iter().map(|c| c.id.clone()).collect(),
        points: points.clone(),
        characters: characters.iter().cloned().collect(),
    };
    let mut left: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    let mut files = Written::new();
    let mut parts = PreparedParts::default();
    for (part, samples, into) in [
        ("training", &data.training, &mut parts.training),
        ("validation", &data.validation, &mut parts.validation),
    ] {
        let numbered: Vec<(String, &Sample)> = (samples.iter().enumerate())
            .map(|(i, s)| (format!("{}{i:06}", &part[..1]), s))
            .collect();
        let made = parallel(&numbered, watch, |(name, s)| {
            let of =
                |e: DataError| DataError::new(&e.code, format!("sample `{}`: {}", s.id, e.message));
            maker.make(name, s).map_err(of)
        })?;
        for outcome in made {
            match outcome? {
                Outcome::Made(samples, written, notes) => {
                    files.extend(written);
                    into.extend(samples);
                    for n in notes {
                        *left.entry((part, n)).or_default() += 1;
                    }
                }
                Outcome::Left(why) => *left.entry((part, why)).or_default() += 1,
            }
        }
    }
    let warnings: Vec<String> = (left.into_iter())
        .map(|((part, why), n)| format!("{part}: {n} {} and were left out", note(why)))
        .collect();
    if parts.training.is_empty() {
        return error(
            "nothing-to-learn",
            format!("nothing is left to learn from: {}", warnings.join("; ")),
        );
    }
    let about = pretty(&PreparedSet {
        format: PREPARED_FORMAT.into(),
        format_version: PREPARED_VERSION,
        task,
        classes,
        points,
        characters,
        size: plan.size,
        normalization: plan.normalization.clone(),
        parts,
    })?;
    files.insert(PREPARED_FILE.into(), digest(&about));
    ov_data::replace(&folder.join(PREPARED_FILE), &about)?;
    ov_data::replace(&folder.join(FILES), &pretty(&Files { warnings, files })?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_smallest_rectangle_lies_along_a_shape() {
        // A 4 × 2 rectangle turned by atan(3/4), with a point inside.
        let (u, v) = ([0.8, 0.6], [-0.6, 0.8]);
        let at = |s: f64, t: f64| [10.0 + s * u[0] + t * v[0], 5.0 + s * u[1] + t * v[1]];
        let points = [
            at(0.0, 0.0),
            at(4.0, 2.0),
            at(2.0, 1.0),
            at(4.0, 0.0),
            at(0.0, 2.0),
        ];
        let [a, b, _, d] = smallest_rectangle(&points).unwrap();
        let length = |p: [f64; 2], q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
        assert!((length(a, b) - 4.0).abs() < 1e-12);
        assert!((length(a, d) - 2.0).abs() < 1e-12);
        assert!(((b[1] - a[1]) / (b[0] - a[0]) - 0.75).abs() < 1e-12);
        assert!(smallest_rectangle(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_none());
    }
}
