//! What an extension adds to datasets and evaluation, with `ov-core` as its
//! only dependency: a metadata field, a check of annotations, an analysis
//! of a dataset, a metric, a transformation, an analysis of a measurement
//! study and a report. The application is the inspection of sealing rings;
//! the rings themselves are annotated with `example.annulus`, a type of
//! [`crate::ExampleSpatialExtension`]. What the application and an
//! evaluation do with them is tested in `ov-eval`.

use std::collections::BTreeMap;

use ov_core::data::{
    Analysis, DataContribution, DataError, FieldKind, FieldValue, Finding, FindingLevel,
    MetadataField, MetricResult, Parameters, TransformEffect, Transformed,
};
use ov_core::serde_json;
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Image, Registrar, RegistryError, SDK_VERSION,
    SummaryTable, Version,
};

use crate::annulus::ANNULUS;

/// Hours the tool that cuts the rings has been in use.
const WEAR: &str = "example.tool_hours";

pub struct ExampleDataExtension;

impl Extension for ExampleDataExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("example.data"),
            name: "Example Dataset Extension".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Demonstrates contributions to datasets and evaluation: a metadata \
                          field, a check, analyses, a metric, a transformation and a report."
                .into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.register_data(DataContribution::field(
            MetadataField::new(WEAR, "Tool hours", FieldKind::Number)
                .described("Hours the tool that cut the ring had been in use.")
                .in_unit("h")
                .between(0.0, 10_000.0),
        ));
        registrar.register_data(on_ring());
        registrar.register_data(wear());
        registrar.register_data(cost());
        registrar.register_data(shading());
        registrar.register_data(wear_drift());
        registrar.register_data(DataContribution::report(
            "example.report.verdict",
            "One line",
            "The study, its samples and how many criteria it met, in one line of text.",
            "txt",
            verdict,
        ));
        Ok(())
    }
}

fn number(parameters: &Parameters, id: &str, otherwise: f64) -> f64 {
    parameters
        .get(id)
        .and_then(FieldValue::as_f64)
        .unwrap_or(otherwise)
}

/// Every thing found on a ring must lie on the ring.
fn on_ring() -> DataContribution {
    DataContribution::rule(
        "example.rule.on_ring",
        "Annotations lie on the ring",
        "Where a sample has an annulus, every other marked thing has to touch it.",
        |sample, _, shapes, _| {
            let Some(image) = sample.images.first() else {
                return Vec::new();
            };
            let size = (image.width, image.height);
            let is_ring = |ty: &str| ty == ANNULUS.as_str();
            let mask = |g| shapes.mask(g, size.0, size.1).ok();
            let placed = || {
                sample
                    .annotations
                    .iter()
                    .filter_map(|a| Some((a, a.geometry.as_ref()?)))
            };
            let rings: Vec<_> = placed()
                .filter(|(_, g)| is_ring(g.ty.as_str()))
                .filter_map(|(_, g)| mask(g))
                .collect();
            if rings.is_empty() {
                return Vec::new();
            }
            placed()
                .filter(|(_, g)| !is_ring(g.ty.as_str()))
                .filter(|(_, g)| {
                    mask(g).is_some_and(|m| {
                        !m.is_empty() && rings.iter().all(|r| r.intersection_area(&m) == Ok(0))
                    })
                })
                .map(|(a, _)| {
                    Finding::new(
                        "example-off-ring",
                        FindingLevel::Warning,
                        format!("`{}` does not touch the ring", a.class),
                    )
                    .of(&sample.id)
                    .on(&a.id)
                })
                .collect()
        },
    )
}

/// Whether samples are there from every stage of the tool's life.
fn wear() -> DataContribution {
    DataContribution::analyzer(
        "example.analysis.tool_wear",
        "Samples by tool wear",
        "Counts the samples in equal stages of the tool's life and says which have none.",
        |input| {
            let life = number(input.parameters, "life", 1000.0);
            let stages = number(input.parameters, "stages", 4.0).round().max(1.0) as usize;
            let (mut counts, mut unknown) = (vec![0u64; stages], 0u64);
            for sample in input.samples {
                match sample.metadata.get(WEAR).and_then(FieldValue::as_f64) {
                    Some(h) if life > 0.0 => {
                        let stage = (h / life * stages as f64).floor().max(0.0) as usize;
                        if let Some(n) = counts.get_mut(stage.min(stages - 1)) {
                            *n += 1;
                        }
                    }
                    _ => unknown += 1,
                }
            }
            let width = life / stages as f64;
            let name =
                |i: usize| format!("{:.0} to {:.0} h", width * i as f64, width * (i + 1) as f64);
            let mut found = Analysis {
                summary: format!(
                    "{} samples with a known tool age, {unknown} without",
                    counts.iter().sum::<u64>()
                ),
                tables: vec![SummaryTable::new(
                    "Samples by tool age",
                    &["Age", "Samples"],
                    (counts.iter().enumerate()).map(|(i, n)| vec![name(i), n.to_string()]),
                )],
                ..Analysis::default()
            };
            for (i, n) in counts.iter().enumerate() {
                found
                    .values
                    .insert(format!("stage_{}", i + 1), Some(*n as f64));
                if *n == 0 {
                    found.findings.push(Finding::new(
                        "example-stage-missing",
                        FindingLevel::Warning,
                        format!("no sample is from a tool of {}", name(i)),
                    ));
                }
            }
            Ok(found)
        },
    )
    .with_parameters(vec![
        MetadataField::new("life", "Tool life", FieldKind::Number)
            .described("Hours after which the tool is changed; 1000 when left out.")
            .in_unit("h")
            .between(1.0, 10_000.0),
        MetadataField::new("stages", "Stages", FieldKind::Integer)
            .described("How many stages are counted; 4 when left out.")
            .between(1.0, 50.0),
    ])
}

/// What the errors of an inspection cost.
fn cost() -> DataContribution {
    DataContribution::metric(
        "example.metric.cost",
        "Cost of errors",
        "Mean cost per part: of every class of a part that was missed, and of every class \
         reported that is not there.",
        |input| {
            let missed = number(input.parameters, "missed", 100.0);
            let wrong = number(input.parameters, "wrong", 5.0);
            let mut sum = 0.0;
            for s in input.samples {
                let classes = |all: &[ov_core::data::Annotation]| {
                    let names = all.iter().map(|a| a.class.clone());
                    names.collect::<std::collections::BTreeSet<_>>()
                };
                let (truth, found) = (classes(s.truth), classes(s.predicted));
                sum += missed * truth.difference(&found).count() as f64
                    + wrong * found.difference(&truth).count() as f64;
            }
            let count = input.samples.len();
            Ok(vec![MetricResult {
                name: "per_part".into(),
                value: (count > 0).then_some(sum / count as f64),
                undefined: (count == 0).then(|| "there are no samples".into()),
                count: count as u64,
                unit: Some("EUR".into()),
            }])
        },
    )
    .with_parameters(vec![
        MetadataField::new("missed", "Missed", FieldKind::Number)
            .described("What a missed defect costs; 100 when left out.")
            .in_unit("EUR")
            .between(0.0, 1e9),
        MetadataField::new("wrong", "False alarm", FieldKind::Number)
            .described("What a false report costs; 5 when left out.")
            .in_unit("EUR")
            .between(0.0, 1e9),
    ])
}

/// Light that comes from the left only.
fn shading() -> DataContribution {
    DataContribution::transformation(
        "example.transform.side_light",
        "Light from one side",
        "Darkens the image evenly towards the right edge.",
        |image, parameters, _| {
            let loss = number(parameters, "loss", 0.5);
            let step = image.format().bytes_per_pixel();
            let width = image.width().max(1) as f64;
            let mut data = Vec::with_capacity(image.data().len());
            for y in 0..image.height() as usize {
                for (i, v) in image.row(y).iter().enumerate() {
                    let x = (i / step) as f64 + 0.5;
                    data.push((f64::from(*v) * (1.0 - loss * x / width)).round() as u8);
                }
            }
            let made = Image::from_vec(image.width(), image.height(), image.format(), data)
                .map_err(|e| DataError::new("invalid-parameter", e.to_string()))?;
            Ok(Transformed {
                image: made,
                mapping: None,
                occluded: Vec::new(),
            })
        },
    )
    .with_effects(&[TransformEffect::Intensity])
    .with_parameters(vec![
        MetadataField::new("loss", "Loss", FieldKind::Number)
            .described("The share of the light missing at the right edge; 0.5 when left out.")
            .between(0.0, 1.0),
    ])
}

/// Whether the error of a measurement goes along with the tool's age.
fn wear_drift() -> DataContribution {
    DataContribution::study(
        "example.study.tool_wear",
        "Error by tool age",
        "The mean error of readings with a new and with a worn tool.",
        |records, parameters| {
            let limit = number(parameters, "worn_from", 500.0);
            let mut groups: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
            for r in records {
                let hours = r.conditions.get(WEAR).and_then(FieldValue::as_f64);
                if let (Some(h), Some(m), Some(known)) = (hours, r.measured, r.reference) {
                    let name = if h < limit { "new" } else { "worn" };
                    groups.entry(name).or_default().push(m - known);
                }
            }
            let mean = |name: &str| {
                let all = groups.get(name)?;
                Some(all.iter().sum::<f64>() / all.len() as f64)
            };
            let (new, worn) = (mean("new"), mean("worn"));
            let mut found = Analysis {
                summary: match (new, worn) {
                    (Some(a), Some(b)) => format!("the mean error changes by {:.4}", b - a),
                    _ => "readings with a new and with a worn tool are needed".into(),
                },
                ..Analysis::default()
            };
            found.values.insert("new".into(), new);
            found.values.insert("worn".into(), worn);
            Ok(found)
        },
    )
    .with_parameters(vec![
        MetadataField::new("worn_from", "Worn from", FieldKind::Number)
            .described("Hours from which a tool counts as worn; 500 when left out.")
            .in_unit("h")
            .between(0.0, 10_000.0),
    ])
}

fn verdict(document: &serde_json::Value) -> Result<String, DataError> {
    let study = &document["study"];
    let name = document["title"]
        .as_str()
        .ok_or_else(|| DataError::new("invalid-report", "the document has no title"))?;
    let gates = document["summary"]["gates"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let met = gates.iter().filter(|g| g["verdict"] == "pass").count();
    Ok(format!(
        "{name}: {} samples, {met} of {} criteria met\n",
        study["samples"],
        gates.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ov_core::data::{
        Annotation, AnnotationSchema, MeasurementRecord, MetricInput, MetricSample, Sample,
        SampleId, Shapes,
    };
    use ov_core::serde_json::json;
    use ov_core::{PixelFormat, Registry};

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleDataExtension).unwrap();
        registry
    }

    fn annotation(class: &str) -> Annotation {
        Annotation {
            class: class.into(),
            ..Annotation::default()
        }
    }

    #[test]
    fn everything_is_found_by_its_id() {
        let registry = registry();
        for (kind, id) in [
            ("metadata_field", WEAR),
            ("rule", "example.rule.on_ring"),
            ("analyzer", "example.analysis.tool_wear"),
            ("metric", "example.metric.cost"),
            ("transformation", "example.transform.side_light"),
            ("study_analyzer", "example.study.tool_wear"),
            ("report", "example.report.verdict"),
        ] {
            assert!(registry.data().find(kind, id).is_ok(), "{kind} `{id}`");
        }
    }

    #[test]
    fn a_stage_without_samples_is_named() {
        let registry = registry();
        let analyzer = registry
            .data()
            .find("analyzer", "example.analysis.tool_wear")
            .unwrap();
        let mut samples = [10.0, 30.0, 260.0, 990.0]
            .into_iter()
            .map(|h| Sample {
                metadata: [(WEAR.to_owned(), FieldValue::Number(h))].into(),
                ..Sample::default()
            })
            .chain([Sample::default()]);
        let schema = AnnotationSchema::default();
        let found = analyzer
            .analyze(ov_core::data::AnalysisInput {
                schema: &schema,
                fields: &[],
                samples: &mut samples,
                shapes: Shapes::new(&registry),
                parameters: &Parameters::new(),
            })
            .unwrap();
        // Stages of 250 hours: two, one, none, one.
        let stage = |i: u32| found.values[&format!("stage_{i}")];
        assert_eq!(
            [1, 2, 3, 4].map(stage),
            [Some(2.0), Some(1.0), Some(0.0), Some(1.0)]
        );
        assert_eq!(found.findings.len(), 1);
        assert!(found.findings[0].message.contains("500 to 750 h"));
        assert!(found.summary.ends_with("1 without"));
    }

    #[test]
    fn errors_have_a_price() {
        let registry = registry();
        let metric = registry
            .data()
            .find("metric", "example.metric.cost")
            .unwrap();
        let (bad, good) = (annotation("bad"), annotation("good"));
        let id = SampleId::numbered(1);
        let sample = |truth, predicted| MetricSample {
            sample: &id,
            group: None,
            size: (40, 40),
            truth,
            predicted,
        };
        let (bad, good) = ([bad], [good]);
        // Right; a defect missed and something else said instead.
        let samples = [sample(&bad, &bad), sample(&bad, &good)];
        let schema = AnnotationSchema::default();
        let of = |samples| {
            metric
                .compute(&MetricInput {
                    schema: &schema,
                    samples,
                    shapes: Shapes::new(&registry),
                    parameters: &Parameters::new(),
                })
                .unwrap()
        };
        assert_eq!(of(&samples)[0].value, Some(52.5));
        let none = of(&[]);
        assert!(none[0].value.is_none() && none[0].undefined.is_some());
    }

    #[test]
    fn the_light_falls_off_to_the_right() {
        let registry = registry();
        let t = registry
            .data()
            .find("transformation", "example.transform.side_light")
            .unwrap();
        let image = Image::from_vec(4, 1, PixelFormat::Gray8, vec![200; 4]).unwrap();
        let made = t.transform(&image, &Parameters::new(), 0).unwrap();
        // 200 · (1 - 0.5 · (x + 0.5) / 4)
        assert_eq!(made.image.data(), &[188, 163, 138, 113]);
    }

    #[test]
    fn a_worn_tool_shows_in_the_error() {
        let registry = registry();
        let study = registry
            .data()
            .find("study_analyzer", "example.study.tool_wear")
            .unwrap();
        let record = |hours: f64, measured: f64| -> MeasurementRecord {
            serde_json::from_value(json!({
                "part": "a", "trial": 1, "measured": measured, "reference": 10.0,
                "conditions": {WEAR: hours},
            }))
            .unwrap()
        };
        let records = [
            record(10.0, 10.0),
            record(900.0, 10.5),
            record(800.0, 10.25),
        ];
        let found = study.study_records(&records, &Parameters::new()).unwrap();
        assert_eq!(found.values["new"], Some(0.0));
        assert_eq!(found.values["worn"], Some(0.375));
    }
}
