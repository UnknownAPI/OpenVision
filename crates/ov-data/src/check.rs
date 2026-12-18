//! Checks of annotations and metadata.
//!
//! What an annotation must be to be stored is checked when it is made
//! (`edit`). Here is what it should be: each check is a rule a person can
//! switch off or give another level, the built-in ones registered like those
//! of an extension. Nothing is repaired: clipping or removing is a change
//! somebody decides on.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Annotation, AnnotationSchema, ClassDefinition, ClassRole, DataContribution, FieldKind, Finding,
    FindingLevel, MeasurementKind, MetadataField, Parameters, ReviewState, Sample, Shapes,
};
use ov_core::{Literal, Mask};
use serde::{Deserialize, Serialize};

use crate::edit::{IMAGE_FRAME, LANDMARKS};
use crate::files::Result;
use crate::query::Query;
use crate::snapshot::{Snapshot, Watch};

/// Findings a report lists; more are counted.
pub const MAX_FINDINGS: usize = 5000;

pub const ANNOTATIONS: &str = "openvision.check.annotations";
pub const QUALITY: &str = "openvision.check.annotation_quality";

/// What to check, and how severe each finding is.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckRequest {
    #[serde(default)]
    pub query: Query,
    /// The rules to apply with their parameters; every registered one when
    /// left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub rules: Option<BTreeMap<String, Parameters>>,
    /// Another level for a kind of finding, by its code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, FindingLevel>>", optional)
    )]
    pub levels: BTreeMap<String, FindingLevel>,
    /// Kinds of findings that do not matter here, by code.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeSet<String>>", optional))]
    pub ignore: BTreeSet<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FindingCount {
    pub code: String,
    pub level: FindingLevel,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CheckReport {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    pub rules: Vec<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub errors: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub warnings: u64,
    pub counts: Vec<FindingCount>,
    /// The first [`MAX_FINDINGS`], errors first.
    pub findings: Vec<Finding>,
}

/// The built-in checks.
pub(crate) fn contributions() -> Vec<DataContribution> {
    vec![
        DataContribution::rule(
            ANNOTATIONS,
            "Annotations fit the schema",
            "Class, geometry, image, coordinate frame, attributes, landmarks, transcription and \
             measurement of every annotation are what the dataset's classes ask for.",
            |sample, schema, shapes, _| {
                let mut found = Found::new(sample);
                for a in &sample.annotations {
                    annotation(&mut found, a, sample, schema, shapes);
                }
                found.findings
            },
        ),
        DataContribution::rule(
            QUALITY,
            "Annotations are plausible",
            "Numbers, sizes and overlaps are within the limits of the classes, labels do not \
             contradict each other, masks have no stray specks, and proposals are decided on.",
            quality,
        )
        .with_parameters(vec![
            MetadataField::new("speck_pixels", "Speck size", FieldKind::Integer)
                .described(
                    "A part of a mask of at most this many pixels, beside a larger one, is \
                     reported as a speck.",
                )
                .between(0.0, 1e9),
        ]),
    ]
}

struct Found<'a> {
    sample: &'a Sample,
    findings: Vec<Finding>,
}

impl<'a> Found<'a> {
    fn new(sample: &'a Sample) -> Self {
        Self {
            sample,
            findings: Vec::new(),
        }
    }

    fn say(&mut self, code: &str, level: FindingLevel, a: Option<&Annotation>, message: String) {
        let mut finding = Finding::new(code, level, message).of(&self.sample.id);
        if let Some(a) = a {
            finding = finding.on(&a.id);
        }
        self.findings.push(finding);
    }
}

fn annotation(
    found: &mut Found<'_>,
    a: &Annotation,
    sample: &Sample,
    schema: &AnnotationSchema,
    shapes: Shapes<'_>,
) {
    use FindingLevel::{Error, Warning};
    if a.class.is_empty() {
        return found.say("missing-class", Error, Some(a), "it has no class".into());
    }
    let Some(class) = schema.class(&a.class) else {
        return found.say(
            "unknown-class",
            Error,
            Some(a),
            format!("the schema has no class `{}`", a.class),
        );
    };
    let image = sample.image(a.image.as_deref());
    if a.image.is_some() && image.is_none() {
        found.say(
            "invalid-image-reference",
            Error,
            Some(a),
            format!(
                "the sample has no image `{}`",
                a.image.as_deref().unwrap_or_default()
            ),
        );
    }
    match (&a.geometry, class.role) {
        (None, ClassRole::Label) => {}
        // A picture of one line of text: what is written there is all of it.
        (None, _) if a.text.is_some() => {}
        (None, _) => found.say(
            "missing-geometry",
            Error,
            Some(a),
            format!(
                "`{}` is something with a place, but none is given",
                class.name
            ),
        ),
        (Some(_), ClassRole::Label) => found.say(
            "geometry-not-allowed",
            Error,
            Some(a),
            format!(
                "`{}` is said of the whole sample and has no place",
                class.name
            ),
        ),
        (Some(g), _) => {
            if !class.types.is_empty() && !class.types.contains(&g.ty) {
                found.say(
                    "geometry-not-allowed",
                    Error,
                    Some(a),
                    format!("`{}` is not annotated with {}", class.name, g.ty),
                );
            }
            let size = image.map(|i| (i.width, i.height));
            geometry(found, a, class, size, shapes);
        }
    }
    for field in &class.attributes {
        match a.attributes.get(&field.id) {
            None if field.required => found.say(
                "missing-attribute",
                Warning,
                Some(a),
                format!("`{}` is not given", field.name),
            ),
            Some(value) => {
                if let Err(problem) = field.check(value) {
                    found.say("invalid-attribute", Error, Some(a), problem);
                }
            }
            None => {}
        }
    }
    for id in a.attributes.keys() {
        if !class.attributes.iter().any(|f| &f.id == id) {
            found.say(
                "unknown-attribute",
                Error,
                Some(a),
                format!("class `{}` has no attribute `{id}`", class.id),
            );
        }
    }
    let readable = a
        .text
        .as_ref()
        .is_some_and(|t| t.unreadable || !t.text.is_empty());
    if class.text && !readable {
        found.say(
            "missing-transcription",
            Warning,
            Some(a),
            "the text is neither transcribed nor marked unreadable".into(),
        );
    }
    measurement(found, a, class);
}

fn geometry(
    found: &mut Found<'_>,
    a: &Annotation,
    class: &ClassDefinition,
    size: Option<(u32, u32)>,
    shapes: Shapes<'_>,
) {
    use FindingLevel::{Error, Warning};
    let Some(g) = &a.geometry else { return };
    let overlay = match shapes.overlay(g) {
        Ok(overlay) => overlay,
        Err(problem) => return found.say("invalid-geometry", Error, Some(a), problem),
    };
    if overlay.frame != IMAGE_FRAME {
        return found.say(
            "wrong-coordinate-frame",
            Error,
            Some(a),
            format!(
                "it is in frame `{}`, not in the pixels of the image",
                overlay.frame
            ),
        );
    }
    if let Some((width, height)) = size {
        match shapes.visible(g, width, height) {
            Ok(0.0) => found.say(
                "outside-image",
                Error,
                Some(a),
                "it is completely outside the image".into(),
            ),
            Ok(share) if share < 1.0 => found.say(
                "out-of-bounds",
                Warning,
                Some(a),
                format!("{:.1} % of it is inside the image", share * 100.0),
            ),
            // An empty mask draws nothing.
            Err(_) if shapes.mask(g, width, height).is_ok_and(|m| m.is_empty()) => found.say(
                "empty-mask",
                Warning,
                Some(a),
                "its mask covers no pixel".into(),
            ),
            _ => {}
        }
        if let Some((w, h)) = mask_size(&g.value) {
            if (w, h) != (width, height) {
                found.say(
                    "mask-size-mismatch",
                    Warning,
                    Some(a),
                    format!("its mask is {w} × {h} pixels, the image {width} × {height}"),
                );
            }
        }
    }
    if let (Some(skeleton), LANDMARKS) = (&class.skeleton, g.ty.as_str()) {
        let points = landmarks(&g.value);
        for point in &skeleton.points {
            match points.get(point.id.as_str()) {
                None => found.say(
                    if point.required {
                        "missing-landmark"
                    } else {
                        "unmarked-landmark"
                    },
                    if point.required {
                        Error
                    } else {
                        FindingLevel::Info
                    },
                    Some(a),
                    format!("landmark `{}` is not marked", point.name),
                ),
                Some(&"missing") if point.required => found.say(
                    "missing-landmark",
                    Warning,
                    Some(a),
                    format!("landmark `{}` is marked as missing", point.name),
                ),
                Some(_) => {}
            }
        }
        for name in points.keys() {
            if !skeleton.points.iter().any(|p| p.id == *name) {
                found.say(
                    "unknown-landmark",
                    Error,
                    Some(a),
                    format!("class `{}` has no landmark `{name}`", class.id),
                );
            }
        }
    }
}

/// The raster a mask value has, if the value has one.
fn mask_size(value: &Literal) -> Option<(u32, u32)> {
    let Literal::Map(fields) = value else {
        return None;
    };
    fields.get("runs")?;
    let side = |name| match fields.get(name) {
        Some(Literal::Int(v)) => u32::try_from(*v).ok(),
        _ => None,
    };
    Some((side("width")?, side("height")?))
}

/// Names and visibilities of landmarks.
pub(crate) fn landmarks(value: &Literal) -> BTreeMap<&str, &str> {
    let Literal::Map(fields) = value else {
        return BTreeMap::new();
    };
    let Some(Literal::List(points)) = fields.get("points") else {
        return BTreeMap::new();
    };
    points
        .iter()
        .filter_map(|p| {
            let Literal::Map(p) = p else { return None };
            let text = |name| match p.get(name) {
                Some(Literal::String(s)) => Some(s.as_str()),
                _ => None,
            };
            Some((text("name")?, text("visibility").unwrap_or("visible")))
        })
        .collect()
}

fn measurement(found: &mut Found<'_>, a: &Annotation, class: &ClassDefinition) {
    use FindingLevel::{Error, Warning};
    let Some(m) = &a.measurement else {
        if class.measurement {
            found.say(
                "missing-measurement",
                Warning,
                Some(a),
                "no expected measurement is given".into(),
            );
        }
        return;
    };
    if m.unit.trim().is_empty() {
        found.say(
            "missing-unit",
            Error,
            Some(a),
            "the measurement has no unit".into(),
        );
    }
    if m.nominal.is_none() && m.value.is_none() && m.lower.is_none() && m.upper.is_none() {
        found.say(
            "missing-measurement",
            Warning,
            Some(a),
            "the measurement has no number".into(),
        );
    }
    if m.kind == MeasurementKind::IndependentReference {
        if m.value.is_none() {
            found.say(
                "missing-measurement",
                Error,
                Some(a),
                "an independent reference states the value that was measured".into(),
            );
        }
        if m.uncertainty.is_none() || m.instrument.trim().is_empty() {
            found.say(
                "reference-without-evidence",
                Warning,
                Some(a),
                "an independent reference without its uncertainty and instrument shows little"
                    .into(),
            );
        }
    }
    let pixels = matches!(m.unit.as_str(), "px" | "px²" | "px2");
    if m.kind == MeasurementKind::WorkflowMeasurement && !pixels && m.calibration.is_none() {
        found.say(
            "missing-calibration",
            Warning,
            Some(a),
            "a physical size measured in an image needs the calibration it was measured with"
                .into(),
        );
    }
}

fn quality(
    sample: &Sample,
    schema: &AnnotationSchema,
    shapes: Shapes<'_>,
    parameters: &Parameters,
) -> Vec<Finding> {
    use FindingLevel::{Error, Info, Warning};
    let mut found = Found::new(sample);
    let live: Vec<&Annotation> = sample
        .annotations
        .iter()
        .filter(|a| a.state != ReviewState::Rejected)
        .collect();
    let truth: Vec<&Annotation> = sample.truth().collect();
    let label = |a: &&&Annotation| {
        schema
            .class(&a.class)
            .is_some_and(|c| c.role == ClassRole::Label)
    };
    // Labels that contradict each other.
    let labels: BTreeSet<&str> = truth
        .iter()
        .filter(label)
        .map(|a| a.class.as_str())
        .collect();
    let accepts: BTreeSet<_> = labels
        .iter()
        .filter_map(|l| schema.class(l))
        .map(|c| c.acceptance)
        .filter(|a| *a != ov_core::data::Acceptance::Undecided)
        .collect();
    let list = || labels.iter().copied().collect::<Vec<_>>().join(", ");
    if schema.single_label && labels.len() > 1 {
        found.say(
            "conflicting-labels",
            Error,
            None,
            format!("a sample has one label, this one has: {}", list()),
        );
    } else if accepts.len() > 1 {
        found.say(
            "conflicting-labels",
            Warning,
            None,
            format!("its labels ask for different decisions: {}", list()),
        );
    }
    if schema.labels().next().is_some() && labels.is_empty() {
        found.say("missing-label", Warning, None, "it has no label".into());
    }
    if truth.is_empty() && live.is_empty() {
        found.say(
            "missing-annotation",
            Info,
            None,
            "nothing is annotated".into(),
        );
    }
    let mut seen = BTreeMap::new();
    for a in truth.iter().filter(label) {
        if let Some(first) = seen.insert(a.class.as_str(), &a.id) {
            found.say(
                "duplicate-label",
                Warning,
                Some(a),
                format!("`{}` is said already by `{first}`", a.class),
            );
        }
    }
    for class in &schema.classes {
        let n = truth.iter().filter(|a| a.class == class.id).count() as u32;
        let wrong = class.minimum_count.is_some_and(|m| n < m)
            || class.maximum_count.is_some_and(|m| n > m);
        if wrong {
            let limit = |l: Option<u32>| l.map_or("any".into(), |l| l.to_string());
            found.say(
                "unexpected-count",
                Warning,
                None,
                format!(
                    "{n} × `{}`; expected {} to {}",
                    class.name,
                    limit(class.minimum_count),
                    limit(class.maximum_count)
                ),
            );
        }
    }
    let speck = parameters
        .get("speck_pixels")
        .and_then(|v| v.as_f64())
        .unwrap_or(4.0) as u64;
    // By class and image.
    type Areas<'a> = Vec<(&'a Annotation, Mask)>;
    let mut masks: BTreeMap<(&str, Option<&str>), Areas<'_>> = BTreeMap::new();
    for a in &live {
        if a.state == ReviewState::Proposed {
            found.say(
                "undecided-proposal",
                Warning,
                Some(a),
                "nobody has decided on this proposal".into(),
            );
        }
        let (Some(class), Some(g), Some(image)) = (
            schema.class(&a.class),
            &a.geometry,
            sample.image(a.image.as_deref()),
        ) else {
            continue;
        };
        let sized = class.minimum_area.is_some() || class.maximum_area.is_some();
        let masked = mask_size(&g.value).is_some();
        if !(sized || masked || class.maximum_overlap.is_some()) {
            continue;
        }
        let Ok(mask) = shapes.mask(g, image.width, image.height) else {
            continue;
        };
        let area = mask.area();
        let outside = class.minimum_area.is_some_and(|m| (area as f64) < m)
            || class.maximum_area.is_some_and(|m| area as f64 > m);
        if outside {
            found.say(
                "unusual-size",
                Warning,
                Some(a),
                format!(
                    "it covers {area} pixels, outside the limits of `{}`",
                    class.name
                ),
            );
        }
        if masked && area > 0 {
            let specks = small_parts(&mask, speck);
            if specks > 0 {
                found.say(
                    "mask-specks",
                    Warning,
                    Some(a),
                    format!("its mask has {specks} separate parts of at most {speck} pixels"),
                );
            }
        }
        if class.maximum_overlap.is_some() {
            masks
                .entry((a.class.as_str(), a.image.as_deref()))
                .or_default()
                .push((a, mask));
        }
    }
    for ((class, _), all) in &masks {
        let most = schema.class(class).and_then(|c| c.maximum_overlap);
        for (i, (a, mask)) in all.iter().enumerate() {
            for (b, other) in &all[..i] {
                let iou = mask.iou(other).ok().flatten().unwrap_or(0.0);
                if most.is_some_and(|m| iou > m) {
                    found.say(
                        "overlapping-annotations",
                        Warning,
                        Some(a),
                        format!("it overlaps `{}` with an IoU of {iou:.2}", b.id),
                    );
                }
            }
        }
    }
    found.findings
}

/// Connected parts of at most `most` pixels, when there is a larger one.
fn small_parts(mask: &Mask, most: u64) -> usize {
    let mut left = mask.clone();
    let (mut small, mut large) = (0, 0);
    while let Some(span) = left.spans().first().copied() {
        let part = left.connected(span.start, span.row);
        if part.area() <= most {
            small += 1;
        } else {
            large += 1;
        }
        // Masks of noise have thousands of parts; enough is known by then.
        if small + large > 1000 {
            break;
        }
        match left.combine(&part, ov_core::MaskOp::Difference) {
            Ok(rest) => left = rest,
            Err(_) => break,
        }
    }
    if large == 0 { 0 } else { small }
}

impl Snapshot {
    /// Applies rules to the samples a query finds.
    pub fn check(
        &self,
        request: &CheckRequest,
        shapes: Shapes<'_>,
        watch: &Watch<'_>,
    ) -> Result<CheckReport> {
        request.query.check()?;
        let data = shapes.registry().data();
        let rules: Vec<(&DataContribution, Parameters)> = match &request.rules {
            None => data
                .of_kind("rule")
                .map(|rule| (rule, Parameters::new()))
                .collect(),
            Some(chosen) => chosen
                .iter()
                .map(|(id, parameters)| {
                    let rule = data.find("rule", id)?;
                    rule.check(parameters)?;
                    Ok((rule, parameters.clone()))
                })
                .collect::<Result<_>>()?,
        };
        let mut report = CheckReport {
            rules: rules.iter().map(|(rule, _)| rule.id.clone()).collect(),
            ..CheckReport::default()
        };
        let header = self.header();
        let mut counts: BTreeMap<(FindingLevel, String), u64> = BTreeMap::new();
        let mut kept: BTreeMap<FindingLevel, Vec<Finding>> = BTreeMap::new();
        self.for_each(watch, |sample| {
            let row = crate::query::Row::of(sample);
            if !request.query.holds(&row, &header.schema) {
                return Ok(());
            }
            report.samples += 1;
            report.annotations += sample.annotations.len() as u64;
            let mut findings = metadata(sample, &header.fields);
            for (rule, parameters) in &rules {
                match rule.check_sample(sample, &header.schema, shapes, parameters) {
                    Ok(more) => findings.extend(more),
                    Err(e) => findings
                        .push(Finding::new(&e.code, FindingLevel::Error, e.message).of(&sample.id)),
                }
            }
            for mut finding in findings {
                if request.ignore.contains(&finding.code) {
                    continue;
                }
                if let Some(level) = request.levels.get(&finding.code) {
                    finding.level = *level;
                }
                *counts
                    .entry((finding.level, finding.code.clone()))
                    .or_default() += 1;
                let list = kept.entry(finding.level).or_default();
                if list.len() < MAX_FINDINGS {
                    list.push(finding);
                }
            }
            Ok(())
        })?;
        for ((level, code), count) in counts {
            match level {
                FindingLevel::Error => report.errors += count,
                FindingLevel::Warning => report.warnings += count,
                FindingLevel::Info => {}
            }
            report.counts.push(FindingCount { code, level, count });
        }
        report.findings = kept.into_values().flatten().take(MAX_FINDINGS).collect();
        Ok(report)
    }
}

fn metadata(sample: &Sample, fields: &[MetadataField]) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut say = |code: &str, level, message: String| {
        findings.push(Finding::new(code, level, message).of(&sample.id));
    };
    if sample.images.is_empty() {
        say(
            "missing-image",
            FindingLevel::Error,
            "the sample has no image".into(),
        );
    }
    for field in fields {
        match sample.metadata.get(&field.id) {
            None if field.required => say(
                "missing-metadata",
                FindingLevel::Warning,
                format!("`{}` is not recorded", field.name),
            ),
            Some(value) => {
                if let Err(problem) = field.check(value) {
                    say("invalid-metadata", FindingLevel::Error, problem);
                }
            }
            None => {}
        }
    }
    findings
}
