//! Proposals: annotations a workflow makes for a person to check.
//!
//! Nothing here changes a dataset. Each function returns the change
//! ([`DataEdit`]) that would, so that it can be looked at first, is applied
//! as one step, and is undone as one. A proposal is never ground truth until
//! a person accepts it, and one never replaces what a person has touched.

use std::collections::BTreeMap;

use ov_core::data::{
    Annotation, AnnotationId, DataError, Provenance, ReviewState, Sample, SampleId, Shapes, Source,
    plane_map,
};
use ov_core::{InterfaceId, MappingValue, MatrixMapping, PlaneMapping, Value};
use serde::{Deserialize, Serialize};

use crate::convert::{Converted, OutputRule};
use crate::edit::{DataEdit, NewAnnotation, Selection};
use crate::files::{Result, error};
use crate::query::Query;
use crate::run::{Extra, InputSource, PreparedWorkflow, Prompts, SampleRun};
use crate::snapshot::{Snapshot, Watch};

/// Failures a report lists; more are only counted.
const LISTED: usize = 200;
const MAX_PROMPTS: usize = 1000;

/// What happens to proposals that are there already.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Existing {
    /// Untouched proposals of the same workflow are replaced.
    #[default]
    ReplaceSame,
    /// They stay; new ones are added.
    Keep,
    /// Samples with any annotation but untouched proposals are left out.
    OnlyUnannotated,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposeRequest {
    #[serde(default)]
    pub query: Query,
    pub rules: Vec<OutputRule>,
    #[serde(default)]
    pub existing: Existing,
    /// `classical` or `model`; found out from the workflow when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<Source>,
}

/// Why a sample got less than it could have.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SampleProblem {
    pub sample: SampleId,
    pub code: String,
    pub message: String,
}

/// What a proposal run gives.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    /// The change to apply; `None` when there is nothing to propose.
    #[cfg_attr(feature = "ts", ts(optional))]
    pub edit: Option<DataEdit>,
    /// Samples it ran on.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    /// Samples something is proposed for.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub with_proposals: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    /// Metadata values it computed.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub values: u64,
    /// Untouched proposals that would be replaced.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub replaced: u64,
    /// Items the rules or the visibility leave out.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub left_out: u64,
    /// Samples in locked partitions, which do not change.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub locked: u64,
    /// Samples left out because they are annotated.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotated: u64,
    /// Problems by code, all of them.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub problem_counts: BTreeMap<String, u64>,
    /// The first of them.
    pub problems: Vec<SampleProblem>,
}

impl Proposal {
    fn problem(&mut self, sample: &SampleId, code: &str, message: &str) {
        *self.problem_counts.entry(code.to_owned()).or_default() += 1;
        if self.problems.len() < LISTED {
            self.problems.push(SampleProblem {
                sample: sample.clone(),
                code: code.to_owned(),
                message: message.to_owned(),
            });
        }
    }

    fn finish(mut self, what: &str, edits: Vec<DataEdit>) -> Self {
        self.edit = (!edits.is_empty()).then(|| DataEdit::Batch {
            summary: what.to_owned(),
            edits,
        });
        self
    }
}

/// How annotations are carried from one image to another.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum Carrier {
    /// The same 3 × 3 matrix (by rows) from the source to every target.
    Matrix { matrix: [f64; 9] },
    /// A workflow that gets the source image and the target and publishes
    /// a transform, a pose or a registration.
    Workflow {
        output: InterfaceId,
        /// The transform leads from the target to the source.
        #[serde(default)]
        inverse: bool,
        /// An output or field with a score, and the least that is enough.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        score: Option<InterfaceId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        minimum_score: Option<f64>,
    },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropagateRequest {
    pub from: SampleId,
    /// Empty: every annotation with a geometry that is ground truth.
    #[serde(default)]
    pub annotations: Vec<AnnotationId>,
    pub to: Query,
    pub carrier: Carrier,
    /// The share of an annotation that must lie in the target image; below
    /// it, it is left out. Half when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum_visible: Option<f64>,
}

/// Interactive assistance: what a person points at becomes a proposal.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssistRequest {
    pub sample: SampleId,
    pub prompts: Prompts,
    pub rules: Vec<OutputRule>,
}

/// What an assistant suggests for one sample: shown, not stored.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    /// Stored with [`DataEdit::Annotate`] when the person wants them.
    pub annotations: Vec<NewAnnotation>,
    pub problems: Vec<SampleProblem>,
    pub duration_ms: f64,
}

/// Whether nobody has looked at it: the only thing a run may replace.
fn untouched(a: &Annotation) -> bool {
    a.source.proposes()
        && a.state == ReviewState::Proposed
        && a.revision == 1
        && !a.locked
        && a.notes.is_empty()
}

impl PreparedWorkflow {
    fn source(&self, wanted: Option<Source>) -> Result<Source> {
        match wanted {
            None if self.uses_model => Ok(Source::Model),
            None => Ok(Source::Classical),
            Some(source) if source.proposes() => Ok(source),
            Some(_) => error(
                "invalid-source",
                "what a workflow makes is `classical`, `model` or `propagation`",
            ),
        }
    }

    /// Adds to a converted annotation what it was made with.
    fn sign(&self, a: &mut NewAnnotation, source: Source) {
        a.source = Some(source);
        let provenance = a.provenance.get_or_insert_default();
        provenance.resources.clone_from(&self.resources);
        provenance.configuration.clone_from(&self.configuration);
    }

    /// Whether a proposal came from this workflow, in any revision of it
    /// and with any settings.
    fn made(&self, a: &Annotation) -> bool {
        let named = |r: &ov_core::data::ResourceLink| {
            r.kind == "workflow"
                && self
                    .resources
                    .first()
                    .is_some_and(|w| w.name == r.name && w.path == r.path)
        };
        a.provenance
            .as_ref()
            .and_then(|p| p.resources.first())
            .is_some_and(named)
    }
}

impl Snapshot {
    pub(crate) fn locked(&self, sample: &Sample) -> bool {
        sample
            .partition
            .as_deref()
            .and_then(|p| self.header().partition(p))
            .is_some_and(|p| p.locked)
    }

    /// Runs a workflow on samples and says what would be proposed.
    pub fn propose(
        &self,
        workflow: &PreparedWorkflow,
        request: &ProposeRequest,
        watch: &Watch<'_>,
    ) -> Result<Proposal> {
        workflow.check_rules(&request.rules, self.header())?;
        if workflow.takes(|i| {
            matches!(
                i,
                InputSource::SourceImage
                    | InputSource::PositivePoints
                    | InputSource::NegativePoints
                    | InputSource::Box
                    | InputSource::Mask
            )
        }) {
            return error(
                "invalid-input",
                "this workflow needs a person to point at something, or another image",
            );
        }
        let source = workflow.source(request.source)?;
        let mut report = Proposal::default();
        let mut chosen = Vec::new();
        for id in self.select(&request.query, watch)? {
            let sample = self.get(&id)?;
            if self.locked(&sample) {
                report.locked += 1;
            } else if request.existing == Existing::OnlyUnannotated
                && sample.annotations.iter().any(|a| !untouched(a))
            {
                report.annotated += 1;
            } else {
                chosen.push(id);
            }
        }
        report.samples = chosen.len() as u64;
        let runs = workflow.each(
            self.reader(),
            &chosen,
            watch,
            |id| self.get(id),
            |_, run| -> Result<(Converted, Vec<AnnotationId>)> {
                let (sample, run) = run?;
                let mut made = workflow.convert(&request.rules, &run, &sample, None, self.header());
                made.annotations
                    .iter_mut()
                    .for_each(|a| workflow.sign(a, source));
                // A failed run says nothing about what was there before.
                let old = if made.problems.is_empty() && request.existing != Existing::Keep {
                    sample
                        .annotations
                        .iter()
                        .filter(|a| untouched(a) && workflow.made(a))
                        .map(|a| a.id.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                Ok((made, old))
            },
        )?;
        let mut edits = Vec::new();
        for (id, run) in chosen.iter().zip(runs) {
            let (made, old) = match run {
                Ok(run) => run,
                Err(e) => {
                    report.problem(id, &e.code, &e.message);
                    continue;
                }
            };
            for p in &made.problems {
                report.problem(id, &p.code, &p.message);
            }
            report.left_out += u64::from(made.left_out);
            report.values += made.fields.len() as u64;
            report.replaced += old.len() as u64;
            report.annotations += made.annotations.len() as u64;
            report.with_proposals += u64::from(!made.annotations.is_empty());
            if !old.is_empty() {
                edits.push(DataEdit::RemoveAnnotations {
                    sample: id.clone(),
                    annotations: old,
                });
            }
            if !made.annotations.is_empty() {
                edits.push(DataEdit::Annotate {
                    sample: id.clone(),
                    annotations: made.annotations,
                });
            }
            for (field, value) in made.fields {
                edits.push(DataEdit::SetField {
                    samples: Selection::from(id),
                    field,
                    value: Some(value),
                });
            }
        }
        let name = workflow.resources.first().map_or("", |r| r.name.as_str());
        let what = if report.annotations == 0 {
            format!("compute {} values with {name}", report.values)
        } else {
            format!("propose {} annotations with {name}", report.annotations)
        };
        Ok(report.finish(&what, edits))
    }

    /// Runs an assistant on one sample with what a person pointed at.
    pub fn assist(
        &self,
        workflow: &PreparedWorkflow,
        request: &AssistRequest,
        watch: &Watch<'_>,
    ) -> Result<Suggestion> {
        workflow.check_rules(&request.rules, self.header())?;
        let prompts = &request.prompts;
        let points = prompts.positive.len() + prompts.negative.len();
        if points > MAX_PROMPTS {
            return error(
                "invalid-input",
                format!("at most {MAX_PROMPTS} points can be given"),
            );
        }
        if points == 0 && prompts.corners.is_none() {
            return error(
                "invalid-input",
                "point at the object or draw a box around it",
            );
        }
        // A prompt nothing reads would be ignored without a word.
        for (given, kind, what) in [
            (
                !prompts.positive.is_empty(),
                InputSource::PositivePoints,
                "points",
            ),
            (
                !prompts.negative.is_empty(),
                InputSource::NegativePoints,
                "negative points",
            ),
            (prompts.corners.is_some(), InputSource::Box, "a box"),
            (prompts.mask.is_some(), InputSource::Mask, "a mask"),
        ] {
            if given && !workflow.takes(|i| *i == kind) {
                return error(
                    "prompt-not-supported",
                    format!("this assistant does not take {what}"),
                );
            }
        }
        let sample = self.get(&request.sample)?;
        let extra = Extra {
            prompts: Some(prompts),
            ..Extra::default()
        };
        let run = workflow.once(self.reader(), &sample, &extra, watch.cancel)?;
        let made = workflow.convert(&request.rules, &run, &sample, None, self.header());
        let source = workflow.source(None)?;
        let mut annotations = made.annotations;
        for a in &mut annotations {
            workflow.sign(a, source);
            if let Some(p) = &mut a.provenance {
                p.configuration.insert(
                    "prompts".into(),
                    serde_json::json!({
                        "positive": prompts.positive,
                        "negative": prompts.negative,
                        "corners": prompts.corners,
                        "mask": prompts.mask.is_some(),
                    }),
                );
            }
        }
        Ok(Suggestion {
            annotations,
            problems: made
                .problems
                .into_iter()
                .map(|p| SampleProblem {
                    sample: request.sample.clone(),
                    code: p.code,
                    message: p.message,
                })
                .collect(),
            duration_ms: run.report.total_duration.as_secs_f64() * 1000.0,
        })
    }

    /// Carries annotations of one sample over to others.
    pub fn propagate(
        &self,
        shapes: Shapes<'_>,
        workflow: Option<&PreparedWorkflow>,
        request: &PropagateRequest,
        watch: &Watch<'_>,
    ) -> Result<Proposal> {
        let origin = self.get(&request.from)?;
        let annotations: Vec<&Annotation> = if request.annotations.is_empty() {
            origin.truth().filter(|a| a.geometry.is_some()).collect()
        } else {
            request
                .annotations
                .iter()
                .map(|id| {
                    origin.annotation(id).ok_or_else(|| {
                        DataError::new(
                            "unknown-annotation",
                            format!("`{}` has no annotation `{id}`", request.from),
                        )
                    })
                })
                .collect::<Result<_>>()?
        };
        if annotations.iter().all(|a| a.geometry.is_none()) {
            return error("invalid-selection", "nothing to carry over has a place");
        }
        let visible = request.minimum_visible.unwrap_or(0.5);
        if !(0.0..=1.0).contains(&visible) {
            return error("invalid-selection", "the visible share is from 0 to 1");
        }
        let mut report = Proposal::default();
        let mut targets = Vec::new();
        for id in self.select(&request.to, watch)? {
            if id == request.from {
                continue;
            }
            if self.locked(self.get(&id)?.as_ref()) {
                report.locked += 1;
            } else {
                targets.push(id);
            }
        }
        report.samples = targets.len() as u64;
        let carried = match (&request.carrier, workflow) {
            (Carrier::Matrix { matrix }, _) => {
                let map = plane_map(*matrix)
                    .map_err(|e| DataError::new("invalid-geometry", e.to_string()))?;
                targets
                    .iter()
                    .map(|id| {
                        let sample = self.get(id)?;
                        Ok(Self::carry(
                            shapes,
                            &request.from,
                            &annotations,
                            &sample,
                            &map,
                            visible,
                        ))
                    })
                    .collect::<Vec<Result<Carried>>>()
            }
            (Carrier::Workflow { .. }, None) => {
                return error("missing-input", "say which workflow finds the transform");
            }
            (Carrier::Workflow { .. }, Some(workflow)) => {
                if !workflow.takes(|i| *i == InputSource::SourceImage) {
                    return error(
                        "missing-input",
                        "one input of the workflow must get the source image",
                    );
                }
                let Some(image) = origin.images.first() else {
                    return error("invalid-image-reference", "the source has no image");
                };
                let image = self.reader().pixels(image)?;
                let extra = Extra {
                    source_image: Some(&image),
                    ..Extra::default()
                };
                workflow.each_with(
                    self.reader(),
                    &targets,
                    watch,
                    &extra,
                    |id| self.get(id),
                    |_, run| {
                        let (sample, run) = run?;
                        let (map, score) = transform(workflow, &request.carrier, &run)?;
                        let mut all = Self::carry(
                            shapes,
                            &request.from,
                            &annotations,
                            &sample,
                            &map,
                            visible,
                        );
                        for a in &mut all.annotations {
                            workflow.sign(a, Source::Propagation);
                            if let (Some(s), Some(p)) = (score, &mut a.provenance) {
                                p.configuration.insert("match_score".into(), s.into());
                            }
                        }
                        Ok(all)
                    },
                )?
            }
        };
        let mut edits = Vec::new();
        for (id, carried) in targets.iter().zip(carried) {
            match carried {
                Ok(all) => {
                    for (code, message) in &all.problems {
                        report.problem(id, code, message);
                    }
                    report.left_out += all.left_out;
                    report.annotations += all.annotations.len() as u64;
                    if !all.annotations.is_empty() {
                        report.with_proposals += 1;
                        edits.push(DataEdit::Annotate {
                            sample: id.clone(),
                            annotations: all.annotations,
                        });
                    }
                }
                Err(e) => report.problem(id, &e.code, &e.message),
            }
        }
        let what = format!(
            "propagate {} annotations from {}",
            report.annotations, request.from
        );
        Ok(report.finish(&what, edits))
    }

    fn carry(
        shapes: Shapes<'_>,
        from: &SampleId,
        annotations: &[&Annotation],
        to: &Sample,
        map: &dyn PlaneMapping,
        minimum: f64,
    ) -> Carried {
        let mut out = Carried::default();
        for a in annotations {
            let Some(geometry) = &a.geometry else {
                continue;
            };
            let Some(image) = to.image(a.image.as_deref()) else {
                out.problems.push((
                    "invalid-image-reference".into(),
                    "the target has no such image".into(),
                ));
                continue;
            };
            let size = (image.width, image.height);
            // Masks end at the border, so how much is seen is asked of the
            // shape before.
            let moved = shapes
                .mapped(geometry, map, None)
                .and_then(|g| Ok((shapes.visible(&g, size.0, size.1)?, g)))
                .and_then(|(seen, g)| {
                    if seen < minimum || seen == 0.0 {
                        return Ok(None);
                    }
                    if shapes.registry().overlay(&g.ty).is_some_and(|o| o.paints()) {
                        return Ok(Some((seen, shapes.mapped(geometry, map, Some(size))?)));
                    }
                    Ok(Some((seen, g)))
                });
            match moved {
                Ok(None) => out.left_out += 1,
                Err(e) => out.problems.push(("invalid-geometry".into(), e)),
                Ok(Some((seen, geometry))) => {
                    let mut configuration = BTreeMap::new();
                    if seen < 1.0 {
                        configuration.insert("visible".into(), seen.into());
                    }
                    out.annotations.push(NewAnnotation {
                        class: a.class.clone(),
                        image: a.image.clone(),
                        geometry: Some(geometry),
                        attributes: a.attributes.clone(),
                        // What is printed on another part is not known.
                        text: None,
                        measurement: None,
                        difficult: None,
                        source: Some(Source::Propagation),
                        score: None,
                        provenance: Some(Provenance {
                            from_sample: Some(from.clone()),
                            from_annotation: Some(a.id.clone()),
                            transformation: map.matrix(),
                            configuration,
                            ..Provenance::default()
                        }),
                    });
                }
            }
        }
        out
    }
}

#[derive(Default)]
struct Carried {
    annotations: Vec<NewAnnotation>,
    left_out: u64,
    problems: Vec<(String, String)>,
}

/// The transform a run found, and how sure it is.
fn transform(
    workflow: &PreparedWorkflow,
    carrier: &Carrier,
    run: &SampleRun,
) -> Result<(MatrixMapping, Option<f64>)> {
    let Carrier::Workflow {
        output,
        inverse,
        score,
        minimum_score,
    } = carrier
    else {
        return error("internal", "no workflow");
    };
    let failed = |m: &str| DataError::new("registration-failed", m.to_owned());
    let mut value = run.output(output)?.clone();
    loop {
        value = match &value {
            Value::Optional(o) => o
                .value()
                .cloned()
                .ok_or_else(|| failed("no transform was found"))?,
            Value::List(l) => match l.items() {
                [] => return Err(failed("nothing was found")),
                [first, ..] => first.clone(),
            },
            _ => break,
        };
    }
    let mut own_score = None;
    let map = loop {
        if let Some(map) = MappingValue::of(&value, workflow.registry()) {
            break map;
        }
        let Some(s) = value.as_struct() else {
            return error(
                "wrong-output-type",
                format!("`{}` is not a transform", value.value_type()),
            );
        };
        if let Some(Value::Bool(false)) = s.field("valid") {
            let why = match s.field("failure") {
                Some(Value::String(t)) if !t.is_empty() => t.to_string(),
                _ => "the registration is not valid".into(),
            };
            return Err(failed(&why));
        }
        own_score = own_score.or(number(s.field("score")));
        let inner = ["transform", "pose"].iter().find_map(|f| s.field(f));
        match inner.cloned() {
            Some(v) => value = v,
            None => {
                return error(
                    "wrong-output-type",
                    format!("`{}` has no transform", value.value_type()),
                );
            }
        }
    };
    let found = match score {
        Some(id) => number(Some(run.output(id)?)),
        None => own_score,
    };
    if let Some(least) = minimum_score {
        match found {
            Some(s) if s >= *least => {}
            Some(s) => {
                return Err(failed(&format!("the score {s:.3} is below {least}")));
            }
            None => return Err(failed("there is no score to compare with the minimum")),
        }
    }
    // The frames are those of two images; annotations are in the pixels of
    // theirs, so only the matrix counts.
    let map = if *inverse { map.inverse() } else { map };
    let Some(matrix) = map.0.matrix() else {
        return error(
            "unsupported-transform",
            "annotations are carried over by a matrix; this transform is not one",
        );
    };
    let map = plane_map(matrix).map_err(|e| DataError::new("invalid-geometry", e.to_string()))?;
    Ok((map, found))
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Float(v) => Some(*v),
        Value::Int(v) => Some(*v as f64),
        Value::Optional(o) => number(o.value()),
        _ => None,
    }
}
