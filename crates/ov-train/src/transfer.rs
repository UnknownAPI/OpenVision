//! Leave to send prepared pictures to another computer (ADR 0070). A person
//! gives it for one backend and one prepared data set, named by its
//! checksum: other pictures, or the same ones changed, need a new one, and
//! so does another file the training begins with.

use std::path::PathBuf;

use ov_core::training::{PreparedData, TrainingBackend, TrainingBackends, WeightsFile, contained};
use ov_data::{
    Author, Dataset, Result, Watch, digest, error, now, pretty, read, read_json, replace,
};
use serde::{Deserialize, Serialize};

use crate::experiment::{Trial, folder_bytes, store};
use crate::prepare::Prepared;

/// What would be sent, and what was allowed.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    pub backend: String,
    /// What the backend says about where it is.
    pub place: String,
    /// SHA-256 of the prepared data.
    pub data: String,
    /// SHA-256 of the model file the training begins with, which is sent,
    /// too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub weights: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub pictures: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Who allowed it; nobody has yet when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub by: Option<Author>,
    #[serde(default)]
    pub at: String,
}

fn file(dataset: &Dataset) -> PathBuf {
    store(dataset).join("transfers.json")
}

/// Everything that was allowed for a dataset.
pub fn allowed(dataset: &Dataset) -> Result<Vec<Transfer>> {
    let file = file(dataset);
    if !file.is_file() {
        return Ok(Vec::new());
    }
    read_json(&file)
}

impl Transfer {
    /// Whether what was allowed is enough for what is wanted.
    fn covers(&self, wanted: &Self) -> bool {
        self.backend == wanted.backend
            && self.data == wanted.data
            && (wanted.weights.is_none() || self.weights == wanted.weights)
    }
}

fn about(
    backend: &dyn TrainingBackend,
    prepared: &Prepared,
    weights: Option<&WeightsFile>,
) -> Result<Option<Transfer>> {
    let description = contained("?", || Ok(backend.describe()))?;
    if !description.remote {
        return Ok(None);
    }
    let parts = &prepared.about().parts;
    Ok(Some(Transfer {
        backend: description.id,
        place: description.description,
        data: prepared.checksum.clone(),
        pictures: (parts.training.len() + parts.validation.len()) as u64,
        bytes: folder_bytes(prepared.folder())
            + weights.map_or(0, |w| std::fs::metadata(&w.file).map_or(0, |m| m.len())),
        weights: match weights {
            Some(w) => Some(match &w.sha256 {
                Some(known) => known.clone(),
                None => digest(&read(std::path::Path::new(&w.file))?),
            }),
            None => None,
        },
        by: None,
        at: String::new(),
    }))
}

/// Refuses a backend that is elsewhere unless a person allowed it to have
/// this data.
pub(crate) fn check(
    dataset: &Dataset,
    backend: &dyn TrainingBackend,
    prepared: &Prepared,
    weights: Option<&WeightsFile>,
) -> Result<()> {
    let Some(wanted) = about(backend, prepared, weights)? else {
        return Ok(());
    };
    if allowed(dataset)?.iter().any(|t| t.covers(&wanted)) {
        return Ok(());
    }
    error(
        "transfer-not-allowed",
        format!(
            "`{}` is on another computer: {} pictures{} ({:.1} MB) would leave this one, and \
             nobody has allowed it",
            wanted.backend,
            wanted.pictures,
            match &wanted.weights {
                Some(_) => " and the model file it begins with",
                None => "",
            },
            wanted.bytes as f64 / 1e6
        ),
    )
}

/// Prepares the data of an experiment and says what would be sent; with
/// `allow`, a person allows it. The answer is empty for a backend of this
/// computer.
pub fn transfer(
    dataset: &Dataset,
    experiment: &str,
    allow: bool,
    backends: &TrainingBackends,
    by: &Author,
    watch: &Watch<'_>,
) -> Result<Option<Transfer>> {
    if allow && by.agent {
        return error(
            "person-required",
            "only a person allows pictures to leave this computer",
        );
    }
    let trial = Trial::open(dataset, experiment)?;
    let (backend, prepared, weights) = trial.prepare_now(dataset, backends, by, watch)?;
    let Some(mut wanted) = about(&*backend, &prepared, weights.as_ref())? else {
        return Ok(None);
    };
    let mut all = allowed(dataset)?;
    if let Some(before) = all.iter().find(|t| t.covers(&wanted)) {
        return Ok(Some(before.clone()));
    }
    if allow {
        wanted.by = Some(by.clone());
        wanted.at = now();
        all.push(wanted.clone());
        replace(&file(dataset), &pretty(&all)?)?;
    }
    Ok(Some(wanted))
}

/// Takes a leave back. What was sent already is elsewhere.
pub fn forbid(dataset: &Dataset, backend: &str, data: &str) -> Result<Vec<Transfer>> {
    let mut all = allowed(dataset)?;
    all.retain(|t| t.backend != backend || t.data != data);
    replace(&file(dataset), &pretty(&all)?)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leave_for_pictures_is_none_for_a_model_file() {
        let of = |data: &str, weights: Option<&str>| Transfer {
            backend: "elsewhere".into(),
            place: String::new(),
            data: data.into(),
            weights: weights.map(String::from),
            pictures: 1,
            bytes: 1,
            by: None,
            at: String::new(),
        };
        assert!(of("a", None).covers(&of("a", None)));
        assert!(!of("a", None).covers(&of("b", None)));
        assert!(!of("a", None).covers(&of("a", Some("w"))));
        assert!(!of("a", Some("v")).covers(&of("a", Some("w"))));
        assert!(of("a", Some("w")).covers(&of("a", Some("w"))));
        // Less than was allowed.
        assert!(of("a", Some("w")).covers(&of("a", None)));
    }
}
