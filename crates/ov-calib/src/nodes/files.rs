//! Targets, observations and calibrations as files. Each is the JSON of
//! one structure with its format and version; a calibration also carries
//! the checksum of its content, which is checked when it is read.

use std::collections::BTreeMap;
use std::sync::Arc;

use ov_core::{
    ExecContext, NodeError, NodeTypeId, PortId, Registrar, ResourceCodec, ResourceError,
    ResourceFile, ResourceFormatDefinition, ResourceSummary, SummaryTable, TypeId, Value,
    read_resource,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{Ports, add, get, node, put, refuse, text};
use crate::calibration::{Calibration, Quality, Status};
use crate::observation::{Observation, ObservationSet};
use crate::record::Part;
use crate::target::Target;

pub const TARGET_FORMAT: &str = "openvision.calibration-target";
pub const OBSERVATIONS_FORMAT: &str = "openvision.calibration-observations";
pub const CALIBRATION_FORMAT: &str = "openvision.calibration";
const VERSION: u32 = 1;
const CATEGORY: &str = "Calibration/Files";

/// A structure that is a file.
trait Stored: Part + Serialize + DeserializeOwned + Send + Sync + 'static {
    const FORMAT: &'static str;
    const SUFFIX: &'static str;
    const INVALID: &'static str;
    fn type_id() -> TypeId;
    /// Refuses what is not one, after reading and before writing.
    fn verify(&self) -> Result<(), ResourceError>;
    /// What is written: a checksum may be filled in.
    fn finished(self) -> Self {
        self
    }
    fn summary(&self) -> ResourceSummary;
}

struct Codec<T>(std::marker::PhantomData<fn() -> T>);

fn bad<T: Stored>(message: impl Into<String>) -> ResourceError {
    ResourceError::new(T::INVALID, message)
}

impl<T: Stored> ResourceCodec for Codec<T> {
    fn encode(&self, value: &Value, stem: &str) -> Result<Vec<ResourceFile>, ResourceError> {
        let v = T::from_value(value)
            .map_err(|e| ResourceError::new("type-mismatch", e))?
            .finished();
        v.verify()?;
        #[derive(Serialize)]
        struct Document<'a, T> {
            format: &'a str,
            format_version: u32,
            content: &'a T,
        }
        let mut json = serde_json::to_string_pretty(&Document {
            format: T::FORMAT,
            format_version: VERSION,
            content: &v,
        })
        .map_err(|e| ResourceError::new("write-failed", e.to_string()))?;
        json.push('\n');
        Ok(vec![ResourceFile {
            name: format!("{stem}{}", T::SUFFIX),
            bytes: json.into_bytes(),
        }])
    }

    fn version_of(&self, main: &[u8]) -> Result<u32, ResourceError> {
        #[derive(serde::Deserialize)]
        struct Head {
            format: String,
            format_version: u32,
        }
        let head: Head = serde_json::from_slice(main)
            .map_err(|e| bad::<T>(format!("not a {} file: {e}", T::FORMAT)))?;
        if head.format != T::FORMAT || head.format_version == 0 {
            return Err(bad::<T>(format!(
                "a `{}` file, not `{}`",
                head.format,
                T::FORMAT
            )));
        }
        Ok(head.format_version)
    }

    fn decode(
        &self,
        main: &[u8],
        _: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
    ) -> Result<Value, ResourceError> {
        self.version_of(main)?;
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document<T> {
            #[allow(dead_code)]
            format: String,
            #[allow(dead_code)]
            format_version: u32,
            content: T,
        }
        let d: Document<T> =
            serde_json::from_slice(main).map_err(|e| bad::<T>(format!("not readable: {e}")))?;
        d.content.verify()?;
        Ok(d.content.to_value())
    }

    fn summarize(&self, value: &Value) -> ResourceSummary {
        T::from_value(value)
            .map(|v| v.summary())
            .unwrap_or_default()
    }
}

fn format_of<T: Stored>(description: &str, loader: &'static str) -> ResourceFormatDefinition {
    ResourceFormatDefinition::new(
        T::type_id(),
        T::FORMAT,
        VERSION,
        T::SUFFIX,
        description,
        Arc::new(Codec::<T>(std::marker::PhantomData)),
    )
    .with_max_bytes(64 * 1024 * 1024)
    .with_loader(NodeTypeId::from_static(loader), PortId::from_static("path"))
    .with_pinned_input(PortId::from_static("checksum"), "checksum")
}

/// SHA-256 of a structure's JSON: what a pinned reference names.
fn print_of<T: Serialize>(v: &T) -> String {
    ov_core::checksum::sha256_text(serde_json::to_string(v).unwrap_or_default().as_bytes())
}

fn details<const N: usize>(list: [(&str, String); N]) -> BTreeMap<String, String> {
    list.into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
}

fn named(name: &str, id: &str) -> Option<String> {
    Some(if name.is_empty() { id } else { name }.to_owned())
}

impl Stored for Target {
    const FORMAT: &'static str = TARGET_FORMAT;
    const SUFFIX: &'static str = ".ovtarget.json";
    const INVALID: &'static str = "invalid-target-file";
    fn type_id() -> TypeId {
        Target::TYPE
    }
    fn verify(&self) -> Result<(), ResourceError> {
        self.check().map_err(bad::<Self>)
    }
    fn summary(&self) -> ResourceSummary {
        let length = |l: &Option<crate::record::Length>| {
            l.as_ref()
                .map(|l| format!("{} {}", l.value, l.unit))
                .unwrap_or_default()
        };
        ResourceSummary {
            name: named(&self.name, &self.id),
            checksum: Some(print_of(self)),
            details: details([
                ("id", self.id.clone()),
                ("version", self.version.to_string()),
                ("kind", self.kind.id().to_owned()),
                ("features", self.points.xy.len().to_string()),
                (
                    "grid",
                    if self.columns > 0 {
                        format!("{} × {}", self.columns, self.rows)
                    } else {
                        String::new()
                    },
                ),
                ("spacing", length(&self.spacing)),
                (
                    "dimensions",
                    if self.certified {
                        "certified"
                    } else {
                        "nominal"
                    }
                    .to_owned(),
                ),
                (
                    "uncertainty",
                    if self.uncertainty.is_some() {
                        length(&self.uncertainty)
                    } else {
                        "unknown".to_owned()
                    },
                ),
            ]),
            tables: Vec::new(),
        }
    }
}

impl Stored for ObservationSet {
    const FORMAT: &'static str = OBSERVATIONS_FORMAT;
    const SUFFIX: &'static str = ".ovobservations.json";
    const INVALID: &'static str = "invalid-observations-file";
    fn type_id() -> TypeId {
        ObservationSet::TYPE
    }
    fn verify(&self) -> Result<(), ResourceError> {
        self.check().map_err(bad::<Self>)
    }
    fn summary(&self) -> ResourceSummary {
        let row = |part: &str, o: &Observation| {
            vec![
                o.view.clone(),
                part.to_owned(),
                o.status.clone(),
                o.ids.len().to_string(),
                (o.ids.len() - o.used().len()).to_string(),
                o.corrected_ids.len().to_string(),
            ]
        };
        let rows = self
            .fitting
            .iter()
            .map(|o| row("fitting", o))
            .chain(self.validation.iter().map(|o| row("validation", o)));
        ResourceSummary {
            name: named(&self.name, &self.target.id),
            checksum: Some(print_of(self)),
            details: details([
                ("target", self.target.reference()),
                ("fitting views", self.fitting.len().to_string()),
                ("validation views", self.validation.len().to_string()),
            ]),
            tables: vec![SummaryTable::new(
                "Views",
                &[
                    "view",
                    "used for",
                    "status",
                    "features",
                    "left out",
                    "corrected",
                ],
                rows,
            )],
        }
    }
}

impl Stored for Calibration {
    const FORMAT: &'static str = CALIBRATION_FORMAT;
    const SUFFIX: &'static str = ".ovcalib.json";
    const INVALID: &'static str = "invalid-calibration-file";
    fn type_id() -> TypeId {
        Calibration::TYPE
    }
    fn verify(&self) -> Result<(), ResourceError> {
        self.check().map_err(bad::<Self>)?;
        let found = self.computed_checksum();
        if self.checksum != found {
            return Err(ResourceError::new(
                "calibration-changed",
                format!(
                    "{} was changed after it was computed: its checksum is {}, its content \
                     gives {found}",
                    self.reference(),
                    if self.checksum.is_empty() {
                        "missing"
                    } else {
                        &self.checksum
                    },
                ),
            ));
        }
        Ok(())
    }
    fn finished(self) -> Self {
        self.sealed()
    }
    fn summary(&self) -> ResourceSummary {
        let quality = |what: &str, q: &Quality| {
            vec![
                what.to_owned(),
                q.views.to_string(),
                q.points.to_string(),
                format!("{:.4}", q.rms),
                format!("{:.4}", q.max),
                q.plane_rms
                    .as_ref()
                    .map(|l| format!("{:.5} {}", l.value, l.unit))
                    .unwrap_or_default(),
            ]
        };
        let mut rows = vec![quality("fit", &self.fit)];
        rows.extend(self.validation.as_ref().map(|v| quality("validation", v)));
        let mut tables = vec![SummaryTable::new(
            "Residuals",
            &[
                "of",
                "views",
                "positions",
                "rms px",
                "max px",
                "rms on the plane",
            ],
            rows,
        )];
        if let Some(c) = &self.camera {
            let sd = |name: &str| {
                let i = self.parameters.iter().position(|p| p == name)?;
                let m = self.covariance.as_ref()?;
                Some(m.values.get(i * (m.columns + 1))?.max(0.0).sqrt())
            };
            tables.push(SummaryTable::new(
                "Camera",
                &["parameter", "value", "standard deviation"],
                Camera::parameter_names(c.model)
                    .into_iter()
                    .zip(c.parameters())
                    .map(|(n, v)| {
                        let u = sd(n).map(|s| format!("{s:.3e}")).unwrap_or_default();
                        vec![n.to_owned(), format!("{v}"), u]
                    }),
            ));
        }
        if !self.assumptions.is_empty() || !self.fit.warnings.is_empty() {
            let row = |k: &str, t: &String| vec![k.to_owned(), t.clone()];
            tables.push(SummaryTable::new(
                "Assumptions and Warnings",
                &["kind", "text"],
                self.assumptions
                    .iter()
                    .map(|t| row("assumption", t))
                    .chain(self.fit.warnings.iter().map(|t| row("warning", t))),
            ));
        }
        ResourceSummary {
            name: named(&self.name, &self.id),
            checksum: Some(self.checksum.clone()),
            details: details([
                ("id", self.id.clone()),
                ("version", self.version.to_string()),
                ("method", self.method.clone()),
                ("status", self.status.id().to_owned()),
                (
                    "image",
                    format!("{} × {}", self.image_width, self.image_height),
                ),
                ("frame", self.frame.clone()),
                ("plane", self.plane.clone()),
                (
                    "unit",
                    if self.plane.is_empty() {
                        String::new()
                    } else {
                        format!("{} {}", self.unit.value, self.unit.unit)
                    },
                ),
                (
                    "camera",
                    self.camera
                        .as_ref()
                        .map(|c| c.model.id().to_owned())
                        .unwrap_or_default(),
                ),
                ("target", self.target.clone()),
                ("created", self.created.clone()),
            ]),
            tables,
        }
    }
}
use crate::camera::Camera;

/// Refuses a calibration somebody withdrew.
pub(super) fn usable(c: &Calibration) -> Result<(), NodeError> {
    if c.status == Status::Invalidated {
        return Err(refuse(
            "calibration-invalidated",
            format!(
                "{} must not be used any more{}{}",
                c.reference(),
                if c.status_note.is_empty() { "" } else { ": " },
                c.status_note
            ),
        ));
    }
    Ok(())
}

/// Reads the file an input names and compares it with the pinned checksum.
fn open<T: Stored>(
    ctx: &ExecContext<'_>,
    definition: &ResourceFormatDefinition,
) -> Result<T, NodeError> {
    let path: String = get(ctx, "path")?;
    let pinned: String = get(ctx, "checksum")?;
    let io = |e: ResourceError| NodeError::io(format!("{path}: {}", e.message)).with_code(e.code);
    let read = read_resource(definition, &ctx.resolve_path(&path)).map_err(io)?;
    for file in &read.files {
        ctx.depends_on(file);
    }
    let v = T::from_value(&read.value).map_err(NodeError::internal)?;
    let found = v.summary().checksum.unwrap_or_default();
    if !pinned.is_empty() && pinned != found {
        return Err(refuse(
            "resource-pin-mismatch",
            format!("{path} is not the version this workflow names: {found}, not {pinned}"),
        ));
    }
    Ok(v)
}

fn target_format() -> ResourceFormatDefinition {
    format_of::<Target>(
        "A calibration target: its features, where they are, and how well that is known.",
        "calib.target.load",
    )
}
fn observations_format() -> ResourceFormatDefinition {
    format_of::<ObservationSet>(
        "What was seen of a target: the views a calibration is computed from and those that \
         validate it, with every exclusion and correction. No images.",
        "calib.observation.load",
    )
}
fn calibration_format() -> ResourceFormatDefinition {
    format_of::<Calibration>(
        "A calibration: model, region, residuals, validation and provenance, verified by its \
         checksum when read.",
        "calib.calibration.load",
    )
    .with_pinned_input(PortId::from_static("version"), "version")
}

fn loader(id: &'static str, name: &str, description: &str) -> ov_core::NodeDefinition {
    node(id, name, CATEGORY, description)
        .takes::<String>("path", "Path", "The file, relative to the workflow.")
        .takes_or::<String>(
            "checksum",
            "Checksum",
            "The exact content the workflow was made with; empty: any.",
            text(""),
        )
}

pub(super) fn register(r: &mut Registrar) {
    r.register_resource_format(target_format());
    r.register_resource_format(observations_format());
    r.register_resource_format(calibration_format());
    add(
        r,
        loader(
            "calib.target.load",
            "Load Calibration Target",
            "Reads a target file (.ovtarget.json).",
        )
        .gives::<Target>("target", "Target", "The target."),
        |ctx| {
            let t: Target = open(ctx, &target_format())?;
            put(ctx, "target", &t)
        },
    );
    add(
        r,
        loader(
            "calib.observation.load",
            "Load Observations",
            "Reads an observation file (.ovobservations.json): the views to compute a \
             calibration from and those to validate it with.",
        )
        .gives::<Target>("target", "Target", "The target every view shows.")
        .gives::<Vec<Observation>>("fitting", "Fitting Views", "For an estimation.")
        .gives::<Vec<Observation>>(
            "validation",
            "Validation Views",
            "For Validate Calibration.",
        ),
        |ctx| {
            let s: ObservationSet = open(ctx, &observations_format())?;
            put(ctx, "target", &s.target)?;
            put(ctx, "fitting", &s.fitting)?;
            put(ctx, "validation", &s.validation)
        },
    );
    add(
        r,
        loader(
            "calib.calibration.load",
            "Load Calibration",
            "Reads a calibration file (.ovcalib.json). Fails when its content does not match its \
             checksum, when it is not the version or content named here, and when it was \
             invalidated. Connect it wherever a mapping is asked for.",
        )
        .takes_or::<String>(
            "version",
            "Version",
            "The version the workflow was made with; empty: any.",
            text(""),
        )
        .gives::<Calibration>("calibration", "Calibration", "The calibration.")
        .gives::<Status>(
            "status",
            "Status",
            "Fitted is not approved: decide what to accept.",
        ),
        |ctx| {
            let c: Calibration = open(ctx, &calibration_format())?;
            let version: String = get(ctx, "version")?;
            if !version.is_empty() && version != c.version.to_string() {
                return Err(refuse(
                    "resource-pin-mismatch",
                    format!("the file holds {}, not version {version}", c.reference()),
                ));
            }
            usable(&c)?;
            put(ctx, "calibration", &c)?;
            put(ctx, "status", &c.status)
        },
    );
}
