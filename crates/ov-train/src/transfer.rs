//! Leave to send prepared pictures to another computer (ADR 0070). A person
//! gives it for one backend and one prepared data set, named by its
//! checksum: other pictures, or the same ones changed, need a new one.

use std::path::PathBuf;

use ov_core::training::{PreparedData, TrainingBackend, TrainingBackends, contained};
use ov_data::{Author, Dataset, Result, Watch, error, now, pretty, read_json, replace};
use serde::{Deserialize, Serialize};

use crate::experiment::{Trial, folder_bytes, store};
use crate::prepare::Prepared;

/// What would be sent, and what was allowed.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    pub backend: String,
    /// What the backend says about where it is.
    pub place: String,
    /// SHA-256 of the prepared data.
    pub data: String,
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

fn about(backend: &dyn TrainingBackend, prepared: &Prepared) -> Result<Option<Transfer>> {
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
        bytes: folder_bytes(prepared.folder()),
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
) -> Result<()> {
    let Some(wanted) = about(backend, prepared)? else {
        return Ok(());
    };
    let known = |t: &Transfer| t.backend == wanted.backend && t.data == wanted.data;
    if allowed(dataset)?.iter().any(known) {
        return Ok(());
    }
    error(
        "transfer-not-allowed",
        format!(
            "`{}` is on another computer: {} pictures ({:.1} MB) would leave this one, and \
             nobody has allowed it",
            wanted.backend,
            wanted.pictures,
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
    let (backend, prepared) = trial.prepare_now(dataset, backends, by, watch)?;
    let Some(mut wanted) = about(&*backend, &prepared)? else {
        return Ok(None);
    };
    let mut all = allowed(dataset)?;
    let known = |t: &&Transfer| t.backend == wanted.backend && t.data == wanted.data;
    if let Some(before) = all.iter().find(known) {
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
