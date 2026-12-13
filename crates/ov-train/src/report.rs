//! Experiments and their models as a document for people.

use std::fmt::Write as _;

use ov_data::{Dataset, Result};
use serde_json::Value as Json;

use crate::compare::compare;
use crate::experiment::Trial;
use crate::models::Candidate;

/// Names and notes are somebody's text: they stay text in a table.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().take(300) {
        match c {
            '\n' | '\r' => out.push(' '),
            '|' | '<' | '>' | '`' | '[' | ']' | '*' | '_' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

fn number(v: f64) -> String {
    if v != 0.0 && v.abs() < 1e-3 {
        format!("{v:.2e}")
    } else {
        format!("{v:.4}")
    }
}

fn value(v: &Json) -> String {
    match v {
        Json::Null => "—".into(),
        Json::String(s) => plain(s),
        other => plain(&other.to_string()),
    }
}

fn word(v: &impl serde::Serialize) -> String {
    value(&serde_json::to_value(v).unwrap_or_default())
}

// Writing to a string cannot fail: the results of `writeln!` are dropped.
pub(crate) fn markdown(dataset: &Dataset, ids: &[String]) -> Result<String> {
    let c = compare(dataset, ids)?;
    let mut out = String::new();
    let name = plain(&dataset.draft().header().name);
    let _ = writeln!(out, "# Training report: {name}\n");
    let _ = writeln!(
        out,
        "| | experiment | state | best checkpoint | time |\n|---|---|---|---|---|"
    );
    for e in &c.experiments {
        let best: Vec<String> = (e.best.iter())
            .map(|(k, v)| format!("{} {}", plain(k), v.map_or("undefined".into(), number)))
            .collect();
        let epoch = (e.best_epoch).map_or_else(String::new, |n| format!("epoch {n}: "));
        let _ = writeln!(
            out,
            "| {} | {} | {} | {epoch}{} | {:.0} s |",
            e.id,
            plain(&e.name),
            word(&e.status),
            best.join(", "),
            e.seconds
        );
    }
    for n in &c.notes {
        let _ = writeln!(out, "\n{n}");
    }
    if !c.differences.is_empty() {
        let ids: String = c
            .experiments
            .iter()
            .map(|e| format!(" {} |", e.id))
            .collect();
        let _ = writeln!(out, "\n## What was set differently\n\n| |{ids}");
        let _ = writeln!(out, "|---|{}", "---|".repeat(c.experiments.len()));
        for d in &c.differences {
            let values: String = d
                .values
                .iter()
                .map(|v| format!(" {} |", value(v)))
                .collect();
            let _ = writeln!(out, "| {} |{values}", plain(&d.path));
        }
    }
    for id in ids {
        about(&mut out, &Trial::open(dataset, id)?)?;
    }
    models(&mut out, dataset, ids);
    Ok(out)
}

fn about(out: &mut String, trial: &Trial) -> Result<()> {
    let (state, d) = (trial.state()?, trial.definition());
    let _ = writeln!(out, "\n## {}: {}\n", trial.id(), plain(&d.name));
    let _ = writeln!(
        out,
        "- {} of {}, seed {}",
        plain(&d.architecture),
        plain(&d.backend),
        d.seed
    );
    if let Ok(c) = trial.contract() {
        let _ = writeln!(
            out,
            "- version {} of the dataset ({}): {} samples to learn from, of {} different parts, \
             {} to validate with",
            d.data.version,
            c.dataset.checksum.as_deref().unwrap_or("no checksum"),
            c.training.samples,
            c.training.independent,
            c.validation.as_ref().map_or(0, |v| v.samples)
        );
        for t in &c.test {
            let _ = writeln!(
                out,
                "- partition {} was kept for tests",
                plain(&t.partition)
            );
        }
        for w in &c.warnings {
            let _ = writeln!(out, "- note: {}", plain(w));
        }
    }
    if let Some(e) = &state.effective {
        let packages: Vec<String> = (e.environment.packages.iter())
            .filter_map(|(k, v)| v.as_ref().map(|v| format!("{k} {v}")))
            .collect();
        let _ = writeln!(
            out,
            "- ran on {} with {}; {}",
            plain(&e.device),
            plain(&e.precision),
            plain(&packages.join(", "))
        );
    }
    if let Some(f) = &state.failure {
        let _ = writeln!(out, "- failed: {}: {}", plain(&f.code), plain(&f.message));
    }
    Ok(())
}

fn models(out: &mut String, dataset: &Dataset, ids: &[String]) {
    let models: Vec<Candidate> = (Candidate::list(dataset).into_iter())
        .filter(|m| ids.contains(&m.model.from.experiment))
        .collect();
    if models.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "\n## Models\n\n| | model | from | stage | size | largest difference to the network | \
         studies of unseen samples |\n|---|---|---|---|---|---|---|"
    );
    for c in &models {
        let m = &c.model;
        let far = (m.verification.iter())
            .flat_map(|v| v.outputs.values())
            .map(|d| d.largest)
            .fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b))));
        let studies: Vec<String> = (m.evidence.iter())
            .filter(|e| e.independent())
            .map(|e| format!("{} ({} samples)", e.study, e.samples))
            .collect();
        let variant = (m.variant.as_deref()).map_or_else(String::new, |v| format!(" {}", plain(v)));
        let _ = writeln!(
            out,
            "| {} | {} {}{variant} | {} | {} | {:.2} MB | {} | {} |",
            m.id,
            plain(&m.model),
            plain(&m.version),
            m.from.experiment,
            word(&m.stage),
            m.bytes as f64 / 1e6,
            far.map_or_else(|| "not proven".into(), number),
            if studies.is_empty() {
                "none".into()
            } else {
                studies.join(", ")
            }
        );
    }
}
