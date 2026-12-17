//! What annotations look like over their image: shapes and handles from the
//! overlay contract of each geometry's type, and the pixels that masks
//! cover as one picture in the colours of their classes. Frontends draw
//! this and know no geometry type themselves.

use std::collections::BTreeMap;
use std::path::Path;

use ov_core::data::{Annotation, AnnotationSchema, DataError, Geometry, SampleId, Shapes};
use ov_core::{Image, Overlay, PixelFormat};
use ov_data::{NewAnnotation, Result, error};
use serde::{Deserialize, Serialize};

use crate::Study;
use crate::service::Desk;

/// Told apart with the common colour-vision deficiencies (Okabe and Ito);
/// for classes without a colour of their own, in the order of the schema.
const COLORS: [&str; 8] = [
    "#56b4e9", "#e69f00", "#009e73", "#cc79a7", "#f0e442", "#0072b2", "#d55e00", "#bbbbbb",
];

/// Which annotations to draw.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "of", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrawRequest {
    /// Those of a sample, on its first image or the one of a role.
    Sample {
        sample: SampleId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        role: Option<String>,
    },
    /// What a study knew of a sample and what came out.
    Result {
        study: String,
        sample: SampleId,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        level: u32,
    },
    /// Annotations that are not stored, such as a suggestion.
    Given {
        sample: SampleId,
        annotations: Vec<NewAnnotation>,
    },
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Drawing {
    /// The image they are drawn over.
    pub width: u32,
    pub height: u32,
    /// In the order given; annotations without a geometry are left out.
    pub annotations: Vec<DrawnAnnotation>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DrawnAnnotation {
    /// Its identifier; of one that is not stored, its place in the list.
    pub id: String,
    pub class: String,
    /// `#rrggbb`: of its class, or one the class is given.
    pub color: String,
    /// What a study found, not what is known.
    pub predicted: bool,
    /// Its pixels are part of the picture of areas.
    pub area: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub overlay: Option<Overlay>,
    /// Why it cannot be drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
}

/// Annotations to draw, whatever they came from.
struct Scene {
    width: u32,
    height: u32,
    schema: AnnotationSchema,
    items: Vec<(String, String, Geometry, bool)>,
}

fn colors(schema: &AnnotationSchema) -> BTreeMap<String, String> {
    let classes = schema.classes.iter().zip(COLORS.iter().cycle());
    classes
        .map(|(c, other)| {
            let own = c.color.as_deref().filter(|c| rgb(c).is_some());
            (c.id.clone(), own.unwrap_or(other).to_ascii_lowercase())
        })
        .collect()
}

fn rgb(color: &str) -> Option<[u8; 3]> {
    let digits = color.strip_prefix('#').filter(|d| d.len() == 6)?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}

impl Desk {
    fn scene(&self, path: &Path, version: Option<&str>, of: &DrawRequest) -> Result<Scene> {
        let stored = |a: Annotation, predicted: bool| {
            a.geometry
                .map(|g| (a.id.to_string(), a.class, g, predicted))
        };
        if let DrawRequest::Result {
            study,
            sample,
            level,
        } = of
        {
            let shared = self.dataset(path)?;
            let dataset = shared.read().unwrap_or_else(|e| e.into_inner());
            let study = Study::open(&dataset, study)?;
            let schema = dataset
                .version(&study.record().definition.version)?
                .header()
                .schema
                .clone();
            let detail = study.detail(&dataset, sample, *level)?;
            let known = detail.truth.into_iter().map(|a| stored(a, false));
            let found = detail.result.predicted.into_iter();
            return Ok(Scene {
                width: detail.width,
                height: detail.height,
                schema,
                items: known
                    .chain(found.map(|a| stored(a, true)))
                    .flatten()
                    .collect(),
            });
        }
        let snapshot = self.snapshot(path, version)?;
        let (sample, role) = match of {
            DrawRequest::Sample { sample, role } => (sample, role.as_deref()),
            DrawRequest::Given { sample, .. } | DrawRequest::Result { sample, .. } => {
                (sample, None)
            }
        };
        let found = snapshot.get(sample)?;
        let Some(image) = found.image(role) else {
            return error("invalid-image-reference", "the sample has no such image");
        };
        let first = found.image(None).is_some_and(|i| i.role == image.role);
        let items = match of {
            DrawRequest::Given { annotations, .. } => annotations
                .iter()
                .enumerate()
                .filter_map(|(i, a)| {
                    let geometry = a.geometry.clone()?;
                    Some((i.to_string(), a.class.clone(), geometry, true))
                })
                .collect(),
            _ => found
                .annotations
                .iter()
                .filter(|a| match &a.image {
                    None => first,
                    Some(role) => *role == image.role,
                })
                .filter_map(|a| stored(a.clone(), false))
                .collect(),
        };
        Ok(Scene {
            width: image.width,
            height: image.height,
            schema: snapshot.header().schema.clone(),
            items,
        })
    }

    /// How annotations are drawn over their image.
    pub fn draw(&self, path: &Path, version: Option<&str>, of: &DrawRequest) -> Result<Drawing> {
        let scene = self.scene(path, version, of)?;
        let (shapes, colors) = (Shapes::new(self.registry()), colors(&scene.schema));
        let annotations = scene.items.into_iter().map(|(id, class, g, predicted)| {
            let (overlay, error) = match shapes.overlay(&g) {
                Ok(overlay) => (Some(overlay), None),
                Err(e) => (None, Some(e)),
            };
            let paints = shapes.registry().overlay(&g.ty).is_some_and(|o| o.paints());
            DrawnAnnotation {
                id,
                color: colors
                    .get(&class)
                    .cloned()
                    .unwrap_or_else(|| COLORS[7].into()),
                class,
                predicted,
                area: paints && error.is_none(),
                overlay,
                error,
            }
        });
        Ok(Drawing {
            width: scene.width,
            height: scene.height,
            annotations: annotations.collect(),
        })
    }

    /// The pixels masks cover, as an RGBA image in the colours of their
    /// classes and transparent elsewhere; the later one on top. Annotations
    /// `shown` refuses are left out. `None`: there are none.
    pub fn areas(
        &self,
        path: &Path,
        version: Option<&str>,
        of: &DrawRequest,
        shown: &dyn Fn(&str, &str) -> bool,
    ) -> Result<Option<Image>> {
        let scene = self.scene(path, version, of)?;
        let (shapes, colors) = (Shapes::new(self.registry()), colors(&scene.schema));
        let (w, h) = (scene.width as usize, scene.height as usize);
        let mut pixels: Vec<u8> = Vec::new();
        for (id, class, geometry, _) in &scene.items {
            let paints = shapes.registry().overlay(&geometry.ty);
            if !paints.is_some_and(|o| o.paints()) || !shown(id, class) {
                continue;
            }
            // What cannot be drawn is said by `draw`.
            let Ok(mask) = shapes.mask(geometry, scene.width, scene.height) else {
                continue;
            };
            if pixels.is_empty() {
                pixels = vec![0; w * h * 4];
            }
            let [r, g, b] = colors.get(class).and_then(|c| rgb(c)).unwrap_or([187; 3]);
            for span in mask.spans() {
                let row = span.row as usize * w;
                let (from, to) = (row + span.start as usize, row + span.end as usize);
                for pixel in pixels[from * 4..to * 4].chunks_exact_mut(4) {
                    pixel.copy_from_slice(&[r, g, b, 255]);
                }
            }
        }
        if pixels.is_empty() {
            return Ok(None);
        }
        Image::from_vec(scene.width, scene.height, PixelFormat::Rgba8, pixels)
            .map(Some)
            .map_err(|e| DataError::new("internal", e.to_string()))
    }
}
