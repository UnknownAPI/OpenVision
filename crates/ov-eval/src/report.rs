//! Reports of studies: one document with everything that was asked, used and
//! found, and writers that turn it into a file. Extensions add writers with
//! `DataContribution::report`; all get the same document.
//!
//! A PDF is printed from the HTML report, which has rules for paper; no
//! library that draws PDF files is part of OpenVision (ADR 0068).

use std::fmt::Write;

use ov_core::Registry;
use ov_core::data::{DataContribution, DataError};
use ov_data::{Dataset, Result, error};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::browse::ResultFilter;
use crate::compare::StudyComparison;
use crate::measurement::MeasurementReport;
use crate::study::Study;
use crate::threshold::ThresholdChoice;

const SCHEMA: &str = "openvision.study-report";
const SCHEMA_VERSION: u32 = 1;
/// Failure cases that are listed of each kind.
const LISTED: usize = 50;

/// What goes into a report besides the study itself.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReportRequest {
    /// What the engineer knows that the numbers do not say.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub limitations: Vec<String>,
    /// Who it is for or what was concluded, as text.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub conclusion: String,
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub measurements: Vec<MeasurementReport>,
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub comparisons: Vec<StudyComparison>,
}

#[derive(Serialize)]
struct Case {
    kind: &'static str,
    total: usize,
    /// Sample, name and what is known of it.
    samples: Vec<(String, String, String)>,
}

impl Study {
    /// Everything a report may say, for programs and for the writers.
    pub fn report(&self, dataset: &Dataset, request: &ReportRequest) -> Result<Value> {
        let record = self.record();
        let summary = self.summary()?;
        let snapshot = self.snapshot(dataset)?;
        let header = snapshot.header();
        let evidence = self.evidence()?;
        let mut cases = Vec::new();
        for (kind, filter) in [
            ("Runs without a valid result", ResultFilter::Invalid),
            ("Defective parts accepted", ResultFilter::FalseAcceptance),
            ("Good parts rejected", ResultFilter::FalseRejection),
            ("Wrong labels", ResultFilter::WrongLabel),
            ("Something missed", ResultFilter::Missed),
            (
                "Something found that is not there",
                ResultFilter::FalseFinding,
            ),
            ("Wrong readings of text", ResultFilter::WrongText),
            (
                "References without a measurement",
                ResultFilter::NotMeasured,
            ),
            (
                "Decisions against the reference",
                ResultFilter::WrongDecision,
            ),
        ] {
            let found: Vec<_> = evidence
                .iter()
                .filter(|e| e.level == 0 && filter.holds(e))
                .collect();
            if found.is_empty() {
                continue;
            }
            let mut samples = Vec::new();
            for e in found.iter().take(LISTED) {
                let list = |set: &std::collections::BTreeSet<String>| {
                    let names: Vec<&str> = set.iter().map(String::as_str).collect();
                    if names.is_empty() {
                        "nothing".to_owned()
                    } else {
                        names.join(", ")
                    }
                };
                let mut about = format!(
                    "is {}, was called {}",
                    list(&e.expected),
                    list(&e.predicted)
                );
                if !e.problems.is_empty() {
                    let _ = write!(about, "; {}: {}", e.state.name(), list(&e.problems));
                }
                let name = snapshot.get(&e.sample)?.name.clone();
                samples.push((e.sample.to_string(), name, about));
            }
            cases.push(Case {
                kind,
                total: found.len(),
                samples,
            });
        }
        let mut limitations = request.limitations.clone();
        limitations.extend(record.warnings.iter().cloned());
        limitations.push(
            "The numbers hold for the samples named here. Whether they hold for other parts, \
             lighting or cameras was not looked at."
                .into(),
        );
        limitations.push("The memory the inspection needs was not measured.".into());
        let options = &record.definition.options;
        let document = json!({
            "schema": SCHEMA,
            "schema_version": SCHEMA_VERSION,
            "title": record.definition.name,
            "objective": record.definition.objective,
            "study": record,
            "dataset": {
                "name": header.name,
                "license": header.license,
                "attribution": header.attribution,
                "classes": header.schema.classes,
                "version": dataset.record(&record.definition.version)?,
                "partitions": header.partitions.iter()
                    .filter(|p| record.partitions.contains_key(&p.id))
                    .collect::<Vec<_>>(),
            },
            "method": method(options),
            "summary": summary,
            "failures": cases,
            "choices": self.choices()?,
            "measurements": request.measurements,
            "comparisons": request.comparisons,
            "limitations": limitations,
            "conclusion": request.conclusion,
        });
        Ok(document)
    }

    /// One row per sample and condition, as comma-separated values.
    pub fn results_csv(&self) -> Result<String> {
        let mut out = String::from(
            "sample,level,group,partition,state,expected,predicted,expected_acceptance,\
             predicted_acceptance,score,found,missed,false_found,duration_ms,problems\n",
        );
        for e in self.evidence()? {
            let list = |set: &std::collections::BTreeSet<String>| {
                set.iter().cloned().collect::<Vec<_>>().join(" ")
            };
            let number = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
            let count =
                |f: fn(&crate::ObjectEvidence) -> u32| e.objects.as_ref().map(|o| f(o).to_string());
            let row = [
                e.sample.to_string(),
                e.level.to_string(),
                e.group.clone(),
                e.partition.clone().unwrap_or_default(),
                e.state.name().into(),
                list(&e.expected),
                list(&e.predicted),
                crate::summary::acceptance_name(e.expected_acceptance).into(),
                crate::summary::acceptance_name(e.predicted_acceptance).into(),
                number(e.score),
                count(|o| o.found).unwrap_or_default(),
                count(|o| o.missed).unwrap_or_default(),
                count(|o| o.false_found).unwrap_or_default(),
                number(e.duration_ms),
                list(&e.problems),
            ];
            line(&mut out, &row);
        }
        Ok(out)
    }
}

/// How the numbers were made, in words.
fn method(options: &crate::EvaluationOptions) -> Vec<String> {
    let c = &options.confidence;
    let level = c.level * 100.0;
    let mut out = vec![
        format!(
            "Intervals are for {level} % confidence. Shares of independent samples have Wilson's \
             interval; everything else is resampled {} times by group (seed {}), because several \
             images of one part say less than images of as many parts. When something never or \
             always happened, the exact interval of Clopper and Pearson over the groups is used.",
            c.resamples, c.seed
        ),
        "A run without a valid result counts as not right; it is never left out. A metric whose \
         denominator is zero is undefined, not zero."
            .into(),
    ];
    let o = &options.objects;
    out.push(format!(
        "A thing is found when its intersection over union with a real one of its class is at \
         least {}{}; each is matched once, in the order of the scores, and further ones are \
         duplicates and false.",
        o.minimum_overlap,
        if o.any_class {
            " (classes are not compared)"
        } else {
            ""
        }
    ));
    let a = &options.areas;
    out.push(format!(
        "Areas are compared pixel by pixel at the resolution of the inspected image{}. A region \
         is seen when {} % of it were found.",
        if a.merged { ", all classes as one" } else { "" },
        a.minimum_coverage * 100.0
    ));
    if options.text.is_some() {
        out.push(
            "Texts are compared as read, and again after the same replacements in both; the \
             second number says nothing about the reading itself."
                .into(),
        );
    }
    out
}

/// Builds a file of a report with a registered writer.
pub fn write_report(registry: &Registry, format: &str, document: &Value) -> Result<String> {
    registry
        .data()
        .find("report", format)?
        .write_report(document)
}

/// Appends a row, quoting what needs it. A cell that a spreadsheet would
/// take for a formula gets an apostrophe.
fn line(out: &mut String, cells: &[String]) {
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let risky =
            cell.starts_with(['=', '+', '-', '@', '\t', '\r']) && cell.parse::<f64>().is_err();
        let cell = if risky {
            format!("'{cell}")
        } else {
            cell.clone()
        };
        if cell.contains([',', '"', '\n', '\r']) {
            let _ = write!(out, "\"{}\"", cell.replace('"', "\"\""));
        } else {
            out.push_str(&cell);
        }
    }
    out.push('\n');
}

pub(crate) fn contributions() -> Vec<DataContribution> {
    let make = |id: &str,
                name: &str,
                about: &str,
                extension: &str,
                write: fn(&Value) -> Result<String>| {
        DataContribution::report(id, name, about, extension, write)
    };
    vec![
        make(
            "openvision.report.json",
            "JSON",
            "The whole document, for programs.",
            "json",
            |d| {
                serde_json::to_string_pretty(d)
                    .map(|t| t + "\n")
                    .map_err(|e| DataError::new("internal", e.to_string()))
            },
        ),
        make(
            "openvision.report.csv",
            "Metrics as CSV",
            "One row per condition and metric, for a spreadsheet.",
            "csv",
            csv,
        ),
        make(
            "openvision.report.markdown",
            "Markdown",
            "The report as text with tables.",
            "md",
            |d| Ok(markdown(&blocks(d)?)),
        ),
        make(
            "openvision.report.html",
            "HTML",
            "The report as one page with charts; print it for a PDF.",
            "html",
            |d| html(d, &blocks(d)?),
        ),
    ]
}

fn check(d: &Value) -> Result<()> {
    if d["schema"] != SCHEMA || d["schema_version"] != SCHEMA_VERSION {
        return error(
            "invalid-report",
            format!("a document of schema `{SCHEMA}` version {SCHEMA_VERSION} is needed"),
        );
    }
    Ok(())
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// A value as a person reads it.
fn plain(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(v) if n.is_f64() => short(v),
            _ => n.to_string(),
        },
        Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
        other => other.to_string(),
    }
}

/// Four significant digits, without an exponent where none is needed.
fn short(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let digits = 3 - v.abs().log10().floor() as i32;
    if (0..=12).contains(&digits) {
        let text = format!("{v:.*}", digits as usize);
        if text.contains('.') {
            return text.trim_end_matches('0').trim_end_matches('.').to_owned();
        }
        text
    } else if digits < 0 {
        format!("{v:.0}")
    } else {
        format!("{v:e}")
    }
}

fn metric(v: &Value) -> String {
    match (&v["value"], &v["undefined"]) {
        (Value::Number(n), _) => short(n.as_f64().unwrap_or_default()),
        (_, Value::String(why)) => format!("undefined ({why})"),
        _ => String::new(),
    }
}

fn csv(d: &Value) -> Result<String> {
    check(d)?;
    let mut out = String::from(
        "level,level_value,metric,name,value,undefined,unit,numerator,denominator,lower,upper,\
         confidence,method,units\n",
    );
    // Not shortened: a program may read it.
    let exact = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    for level in items(&d["summary"]["levels"]) {
        for m in items(&level["metrics"]) {
            let i = &m["interval"];
            let row = [
                &level["name"],
                &level["value"],
                &m["id"],
                &m["name"],
                &m["value"]["value"],
                &m["value"]["undefined"],
                &m["unit"],
                &m["counts"][0],
                &m["counts"][1],
                &i["lower"],
                &i["upper"],
                &i["confidence"],
                &i["method"],
                &i["units"],
            ]
            .map(exact);
            line(&mut out, &row);
        }
    }
    Ok(out)
}

/// A part of a report, before it becomes Markdown or HTML.
enum Block {
    Heading(u8, String),
    Text(String),
    List(Vec<String>),
    Table(Vec<String>, Vec<Vec<String>>),
}

fn named(v: &Value) -> Vec<String> {
    vec!["".into(), plain(v)]
}

/// The report in the order it is read.
fn blocks(d: &Value) -> Result<Vec<Block>> {
    use Block::{Heading, List, Table, Text};
    check(d)?;
    let study = &d["study"];
    let mut out = vec![Heading(1, plain(&d["title"]))];
    if d["objective"] != "" {
        out.push(Text(plain(&d["objective"])));
    }
    if d["conclusion"] != "" {
        out.push(Heading(2, "Conclusion".into()));
        out.push(Text(plain(&d["conclusion"])));
    }
    let gates = items(&d["summary"]["gates"]);
    if !gates.is_empty() {
        out.push(Heading(2, "Criteria".into()));
        out.push(Table(
            [
                "Metric",
                "Condition",
                "Minimum",
                "Maximum",
                "Found",
                "Verdict",
                "Why",
            ]
            .map(Into::into)
            .into(),
            gates
                .iter()
                .map(|g| {
                    vec![
                        plain(&g["gate"]["metric"]),
                        plain(&g["gate"]["level"]),
                        plain(&g["gate"]["minimum"]),
                        plain(&g["gate"]["maximum"]),
                        metric(&g["found"]["value"]),
                        plain(&g["verdict"]).replace('_', " "),
                        plain(&g["reason"]),
                    ]
                })
                .collect(),
        ));
        out.push(Text(
            "Meeting these criteria approves nothing for production; it says what was asked and \
             what was found."
                .into(),
        ));
    }
    results(d, &mut out);
    let failures = items(&d["failures"]);
    out.push(Heading(2, "Failure cases".into()));
    if failures.is_empty() {
        out.push(Text("None under the first condition.".into()));
    }
    for f in failures {
        let samples = items(&f["samples"]);
        let total = f["total"].as_u64().unwrap_or(0);
        out.push(Heading(3, format!("{} ({total})", plain(&f["kind"]))));
        out.push(Table(
            ["Sample", "Name", "What is known"].map(Into::into).into(),
            samples
                .iter()
                .map(|s| items(s).iter().map(plain).collect())
                .collect(),
        ));
        if total > samples.len() as u64 {
            out.push(Text(format!(
                "{} more are in the study.",
                total - samples.len() as u64
            )));
        }
    }
    for m in items(&d["measurements"]) {
        measurement(m, &mut out);
    }
    for c in items(&d["comparisons"]) {
        comparison(c, &mut out);
    }
    let choices: Vec<ThresholdChoice> =
        serde_json::from_value(d["choices"].clone()).unwrap_or_default();
    if !choices.is_empty() {
        out.push(Heading(2, "Thresholds chosen with these samples".into()));
        out.push(Table(
            ["When", "Who", "Threshold", "Why"].map(Into::into).into(),
            choices
                .iter()
                .map(|c| {
                    vec![
                        c.at.clone(),
                        c.by.name.clone(),
                        short(c.request.threshold),
                        c.request.reason.clone(),
                    ]
                })
                .collect(),
        ));
    }
    out.push(Heading(2, "What was evaluated".into()));
    let dataset = &d["dataset"];
    let mut rows = vec![
        vec!["Study".into(), plain(&study["id"])],
        vec![
            "Dataset".into(),
            format!(
                "{} {} ({})",
                plain(&dataset["name"]),
                plain(&study["definition"]["version"]),
                plain(&study["dataset"]["checksum"])
            ),
        ],
        vec!["Samples".into(), plain(&study["samples"])],
        vec!["Licence".into(), plain(&dataset["license"])],
        vec!["Begun".into(), plain(&study["created"])],
        vec!["Completed".into(), plain(&study["completed"])],
        vec!["By".into(), plain(&study["by"]["name"])],
    ];
    for r in items(&study["resources"]) {
        rows.push(vec![
            plain(&r["kind"]),
            format!("{} ({})", plain(&r["name"]), plain(&r["checksum"])),
        ]);
    }
    out.push(Table(named(&json!("")), rows));
    let map = |title: &str, v: &Value, out: &mut Vec<Block>| {
        if let Some(entries) = v.as_object().filter(|m| !m.is_empty()) {
            out.push(Heading(3, title.into()));
            let rows = entries.iter().map(|(k, v)| {
                let k = if k.is_empty() { "no partition" } else { k };
                vec![k.to_owned(), plain(v)]
            });
            out.push(Table(named(&json!("")), rows.collect()));
        }
    };
    map("Partitions", &study["partitions"], &mut out);
    map("Inputs and settings", &study["configuration"], &mut out);
    out.push(Heading(3, "Classes".into()));
    out.push(Table(
        ["Class", "Name", "Role", "Means for the part"]
            .map(Into::into)
            .into(),
        items(&dataset["classes"])
            .iter()
            .map(|c| {
                ["id", "name", "role", "acceptance"]
                    .map(|k| plain(&c[k]))
                    .into()
            })
            .collect(),
    ));
    let environment = &study["environment"];
    out.push(Heading(3, "Computer and software".into()));
    out.push(Text(format!(
        "{} with {} logical processors, {} {}",
        plain(&environment["processor"]),
        plain(&environment["logical_processors"]),
        plain(&environment["os"]),
        plain(&environment["architecture"])
    )));
    map("Versions", &environment["software"], &mut out);
    out.push(Heading(2, "Method".into()));
    out.push(List(items(&d["method"]).iter().map(plain).collect()));
    out.push(Heading(2, "Known limitations".into()));
    out.push(List(items(&d["limitations"]).iter().map(plain).collect()));
    Ok(out)
}

fn results(d: &Value, out: &mut Vec<Block>) {
    use Block::{Heading, Table, Text};
    let levels = items(&d["summary"]["levels"]);
    out.push(Heading(2, "Results".into()));
    for level in levels {
        if levels.len() > 1 {
            out.push(Heading(3, format!("Condition: {}", plain(&level["name"]))));
        }
        let states: Vec<String> = level["states"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| format!("{v} {}", k.replace('_', " ")))
            .collect();
        out.push(Text(format!(
            "{} samples, {} of them independent: {}.",
            plain(&level["samples"]),
            plain(&level["independent"]),
            states.join(", ")
        )));
        let rows = items(&level["metrics"]).iter().map(|m| {
            let i = &m["interval"];
            let unit = plain(&m["unit"]);
            vec![
                plain(&m["name"]),
                format!("{} {unit}", metric(&m["value"])).trim().to_owned(),
                match (&i["lower"], &i["upper"]) {
                    (Value::Number(a), Value::Number(b)) => format!(
                        "{} to {}",
                        short(a.as_f64().unwrap_or_default()),
                        short(b.as_f64().unwrap_or_default())
                    ),
                    _ => "–".into(),
                },
                match (&m["counts"][0], &m["counts"][1]) {
                    (Value::Number(a), Value::Number(b)) => format!("{a} of {b}"),
                    _ => String::new(),
                },
                items(&m["notes"])
                    .iter()
                    .map(plain)
                    .collect::<Vec<_>>()
                    .join(" "),
            ]
        });
        out.push(Table(
            ["Metric", "Value", "Interval", "Counts", "Keep in mind"]
                .map(Into::into)
                .into(),
            rows.collect(),
        ));
        let confusion = &level["details"]["confusion"];
        if let Some(classes) = confusion["classes"].as_array().filter(|c| c.len() < 40) {
            out.push(Text("Is (rows) and was called (columns):".into()));
            let mut head = vec![String::new()];
            head.extend(classes.iter().map(plain));
            head.extend(["abstained".into(), "invalid".into()]);
            let rows = classes.iter().map(|t| {
                let truth = plain(t);
                let cell = |v: &Value| if v.is_null() { "0".into() } else { plain(v) };
                let mut row = vec![truth.clone()];
                row.extend(
                    classes
                        .iter()
                        .map(|p| cell(&confusion["counts"][&truth][plain(p)])),
                );
                row.push(cell(&confusion["abstained"][&truth]));
                row.push(cell(&confusion["invalid"][&truth]));
                row
            });
            out.push(Table(head, rows.collect()));
        }
    }
}

fn measurement(m: &Value, out: &mut Vec<Block>) {
    use Block::{Heading, List, Table, Text};
    let unit = plain(&m["unit"]);
    out.push(Heading(
        2,
        format!("Measurement system: {} in {unit}", plain(&m["quantity"])),
    ));
    out.push(Text(format!(
        "{} readings of {} parts, {} without a result.",
        plain(&m["readings"]),
        plain(&m["parts"]),
        plain(&m["missing"])
    )));
    let refused = |v: &Value| {
        let why = &v["refused"]["message"];
        (!why.is_null()).then(|| plain(why))
    };
    let mut rows = Vec::new();
    let errors = &m["errors"]["done"]["all"];
    if errors.is_object() {
        for (name, v) in [
            ("Bias (mean error)", &errors["bias"]["mean"]),
            ("Bias, lower limit", &errors["bias"]["lower"]),
            ("Bias, upper limit", &errors["bias"]["upper"]),
            ("Mean absolute error", &errors["mean_absolute"]),
            ("Root mean square error", &errors["root_mean_square"]),
            (
                "Standard deviation of the error",
                &errors["signed"]["standard_deviation"],
            ),
            ("Largest absolute error", &errors["largest_absolute"]),
        ] {
            rows.push(vec![name.into(), format!("{} {unit}", metric(v))]);
        }
    }
    if !rows.is_empty() {
        out.push(Table(vec!["Error".into(), "Value".into()], rows));
    }
    let gauge = &m["gauge"];
    if let Some(why) = refused(gauge) {
        out.push(Text(format!("The gauge study was refused: {why}.")));
    } else if gauge.is_object() {
        out.push(Heading(3, "Repeatability and reproducibility".into()));
        let study = &gauge["done"];
        out.push(Text(format!(
            "{} study: {} parts, {} operators, {} repeats. Study variation is {} standard \
             deviations.",
            plain(&study["design"]),
            plain(&study["parts"]),
            plain(&study["operators"]),
            plain(&study["repeats"]),
            plain(&study["options"]["study_factor"])
        )));
        let rows = items(&study["components"]).iter().map(|c| {
            vec![
                plain(&c["source"]).replace('_', " "),
                plain(&c["standard_deviation"]),
                metric(&c["percent_contribution"]),
                metric(&c["percent_study_variation"]),
                metric(&c["percent_tolerance"]),
            ]
        });
        out.push(Table(
            [
                "Source",
                "Standard deviation",
                "% of variance",
                "% of study variation",
                "% of tolerance",
            ]
            .map(Into::into)
            .into(),
            rows.collect(),
        ));
        out.push(Text(
            "Computed by analysis of variance. No compliance with a standard or manual is \
             claimed."
                .into(),
        ));
    }
    let fit = &m["linearity"]["done"]["fit"];
    if fit.is_object() {
        out.push(Text(format!(
            "Linearity: the error changes by {} {unit} per {unit} of the reference (p = {}).",
            plain(&fit["slope"]),
            metric(&fit["slope_p_value"])
        )));
    }
    out.push(List(items(&m["notes"]).iter().map(plain).collect()));
}

fn comparison(c: &Value, out: &mut Vec<Block>) {
    use Block::{Heading, List, Table, Text};
    out.push(Heading(
        2,
        format!(
            "Comparison of {} ({}) and {} ({})",
            plain(&c["first"]),
            plain(&c["first_name"]),
            plain(&c["second"]),
            plain(&c["second_name"])
        ),
    ));
    out.push(Text(format!(
        "On the {} samples both have.",
        plain(&c["common"])
    )));
    let mut notes: Vec<String> = items(&c["differs"])
        .iter()
        .map(|v| format!("Not the same: {}", plain(v)))
        .collect();
    notes.extend(items(&c["warnings"]).iter().map(plain));
    out.push(List(notes));
    let rows = items(&c["metrics"]).iter().map(|m| {
        let i = &m["interval"];
        vec![
            plain(&m["name"]),
            metric(&m["first"]),
            metric(&m["second"]),
            metric(&m["difference"]),
            if i.is_object() {
                format!("{} to {}", plain(&i["lower"]), plain(&i["upper"]))
            } else {
                "–".into()
            },
            plain(&m["verdict"]).replace('_', " "),
        ]
    });
    out.push(Table(
        [
            "Metric",
            "First",
            "Second",
            "Difference",
            "Interval",
            "Second is",
        ]
        .map(Into::into)
        .into(),
        rows.collect(),
    ));
}

fn markdown(blocks: &[Block]) -> String {
    // Text of a dataset must not become markup.
    let safe = |t: &str| {
        let mut out = String::new();
        for c in t.chars() {
            match c {
                '|' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '\\' | '#' => {
                    out.push('\\');
                    out.push(c);
                }
                '\n' | '\r' => out.push(' '),
                c => out.push(c),
            }
        }
        out
    };
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Heading(level, t) => {
                let _ = writeln!(out, "{} {}\n", "#".repeat(usize::from(*level)), safe(t));
            }
            Block::Text(t) => {
                let _ = writeln!(out, "{}\n", safe(t));
            }
            Block::List(all) => {
                for t in all {
                    let _ = writeln!(out, "- {}", safe(t));
                }
                out.push('\n');
            }
            Block::Table(head, rows) => {
                let mut row = |cells: &[String]| {
                    let cells: Vec<String> = cells.iter().map(|c| safe(c)).collect();
                    let _ = writeln!(out, "| {} |", cells.join(" | "));
                };
                row(head);
                row(&vec!["---".to_owned(); head.len()]);
                rows.iter().for_each(|r| row(r));
                out.push('\n');
            }
        }
    }
    out
}

fn escape(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const STYLE: &str = "\
body{font:15px/1.5 system-ui,sans-serif;color:#1c2126;background:#fff;max-width:68rem;margin:2rem auto;padding:0 1.25rem}\
h1{font-size:1.7rem;margin:0 0 .5rem}h2{font-size:1.2rem;margin:2.2rem 0 .6rem;border-bottom:1px solid #d5dae0;padding-bottom:.25rem}\
h3{font-size:1rem;margin:1.4rem 0 .4rem}.wide{overflow-x:auto}\
table{border-collapse:collapse;font-size:.86rem;font-variant-numeric:tabular-nums}\
th,td{border-bottom:1px solid #e3e7eb;padding:.3rem .8rem .3rem 0;text-align:left;vertical-align:top;overflow-wrap:anywhere}\
th{color:#56616c;font-weight:600}figure{display:inline-block;margin:.5rem 1.5rem .5rem 0}\
figcaption{font-size:.82rem;color:#56616c}svg text{font:11px system-ui,sans-serif;fill:#56616c}\
@media print{body{margin:0;max-width:none;font-size:11px}h2,h3{break-after:avoid}tr,figure{break-inside:avoid}}";

fn html(d: &Value, blocks: &[Block]) -> Result<String> {
    let mut out = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n<title>{}</title>\n\
         <style>{STYLE}</style>\n</head>\n<body>\n",
        escape(&plain(&d["title"]))
    );
    for block in blocks {
        match block {
            Block::Heading(level, t) => {
                let _ = writeln!(out, "<h{level}>{}</h{level}>", escape(t));
                if t == "Results" {
                    charts(d, &mut out);
                }
            }
            Block::Text(t) => {
                let _ = writeln!(out, "<p>{}</p>", escape(t));
            }
            Block::List(all) => {
                out.push_str("<ul>");
                for t in all {
                    let _ = write!(out, "<li>{}</li>", escape(t));
                }
                out.push_str("</ul>\n");
            }
            Block::Table(head, rows) => {
                out.push_str("<div class=\"wide\"><table>");
                if head.iter().any(|h| !h.is_empty()) {
                    out.push_str("<thead><tr>");
                    for h in head {
                        let _ = write!(out, "<th>{}</th>", escape(h));
                    }
                    out.push_str("</tr></thead>");
                }
                out.push_str("<tbody>");
                for row in rows {
                    out.push_str("<tr>");
                    for c in row {
                        let _ = write!(out, "<td>{}</td>", escape(c));
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table></div>\n");
            }
        }
    }
    out.push_str("</body>\n</html>\n");
    Ok(out)
}

/// Plot area of a chart: 280 × 200 at (46, 10).
const PLOT: [f64; 4] = [46.0, 10.0, 280.0, 200.0];

struct Axes {
    x: [f64; 2],
    y: [f64; 2],
}

impl Axes {
    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        let [left, top, width, height] = PLOT;
        let part = |v: f64, [a, b]: [f64; 2]| if b > a { (v - a) / (b - a) } else { 0.5 };
        (
            left + width * part(x, self.x),
            top + height * (1.0 - part(y, self.y)),
        )
    }

    fn open(&self, out: &mut String, title: &str) {
        let [left, top, width, height] = PLOT;
        let _ = write!(
            out,
            "<figure><figcaption>{0}</figcaption><svg width=\"340\" height=\"236\" \
             viewBox=\"0 0 340 236\" role=\"img\" aria-label=\"{0}\">\
             <rect x=\"{left}\" y=\"{top}\" width=\"{width}\" height=\"{height}\" fill=\"none\" \
             stroke=\"#d5dae0\"/>",
            escape(title)
        );
        for (x, anchor) in [(self.x[0], "start"), (self.x[1], "end")] {
            let (px, _) = self.at(x, self.y[0]);
            let _ = write!(
                out,
                "<text x=\"{px}\" y=\"228\" text-anchor=\"{anchor}\">{}</text>",
                short(x)
            );
        }
        for y in self.y {
            let (_, py) = self.at(self.x[0], y);
            let _ = write!(
                out,
                "<text x=\"42\" y=\"{}\" text-anchor=\"end\">{}</text>",
                py + 4.0,
                short(y)
            );
        }
    }

    fn line(&self, out: &mut String, points: &[(f64, f64)], colour: &str) {
        let text: Vec<String> = points
            .iter()
            .map(|(x, y)| {
                let (x, y) = self.at(*x, *y);
                format!("{x:.1},{y:.1}")
            })
            .collect();
        let _ = write!(
            out,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"1.8\"/>",
            text.join(" ")
        );
    }
}

fn charts(d: &Value, out: &mut String) {
    let levels = items(&d["summary"]["levels"]);
    let Some(first) = levels.first() else { return };
    const UNIT: [f64; 2] = [0.0, 1.0];
    let scores = &first["details"]["scores"];
    let points = |list: &Value, x: &str, y: &str| -> Vec<(f64, f64)> {
        let number = |v: &Value| v.as_f64().or_else(|| v["value"].as_f64());
        items(list)
            .iter()
            .filter_map(|p| Some((number(&p[x])?, number(&p[y])?)))
            .collect()
    };
    let roc = points(&scores["roc"], "false_positive_rate", "true_positive_rate");
    if roc.len() > 1 {
        let axes = Axes { x: UNIT, y: UNIT };
        axes.open(out, "Defects found (up) by good parts rejected (right)");
        axes.line(out, &[(0.0, 0.0), (1.0, 1.0)], "#c3cad1");
        axes.line(out, &roc, "#1769aa");
        out.push_str("</svg></figure>\n");
    }
    let curve = points(&scores["precision_recall"], "recall", "precision");
    if curve.len() > 1 {
        let axes = Axes { x: UNIT, y: UNIT };
        axes.open(out, "Precision (up) by defects found (right)");
        axes.line(out, &curve, "#1769aa");
        out.push_str("</svg></figure>\n");
    }
    let histograms = &scores["histograms"];
    if let Some(classes) = histograms["classes"].as_object() {
        let bins = |c: &Value| -> Vec<f64> {
            items(&c["bins"]).iter().filter_map(Value::as_f64).collect()
        };
        let most = classes.values().flat_map(&bins).fold(1.0, f64::max);
        let low = histograms["lower"].as_f64().unwrap_or(0.0);
        let high = histograms["upper"].as_f64().unwrap_or(1.0);
        let axes = Axes {
            x: [low, high],
            y: [0.0, most],
        };
        axes.open(out, "Scores of good (green) and defective parts (orange)");
        for (name, class) in classes {
            let bins = bins(class);
            let width = (high - low) / bins.len().max(1) as f64;
            let mut steps = Vec::new();
            for (i, n) in bins.iter().enumerate() {
                let x = low + width * i as f64;
                steps.extend([(x, *n), (x + width, *n)]);
            }
            let colour = if name == "good" { "#2e7d4f" } else { "#c2571a" };
            axes.line(out, &steps, colour);
        }
        out.push_str("</svg></figure>\n");
    }
    // How the main metrics go along with what varies.
    if levels.iter().filter(|l| l["value"].is_number()).count() > 1 {
        for m in items(&first["metrics"])
            .iter()
            .filter(|m| m["unit"].is_null())
        {
            let id = &m["id"];
            let curve: Vec<(f64, f64)> = levels
                .iter()
                .filter_map(|l| {
                    let found = items(&l["metrics"]).iter().find(|n| &n["id"] == id)?;
                    Some((l["value"].as_f64()?, found["value"]["value"].as_f64()?))
                })
                .collect();
            let within = curve.iter().all(|(_, y)| (0.0..=1.0).contains(y));
            let varies = curve.iter().any(|(_, y)| *y != curve[0].1);
            if curve.len() < 2 || !within || !varies {
                continue;
            }
            let (low, high) = curve
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (x, _)| {
                    (a.min(*x), b.max(*x))
                });
            let axes = Axes {
                x: [low, high],
                y: UNIT,
            };
            axes.open(out, &plain(&m["name"]));
            axes.line(out, &curve, "#1769aa");
            out.push_str("</svg></figure>\n");
        }
    }
}
