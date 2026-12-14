//! One sample looked at again in the workflow itself: what a run of it needs,
//! and what is not as it was in the study. Nothing is run here.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ov_core::core_types;
use ov_core::data::{DataError, FieldValue, SampleId};
use ov_core::{InterfaceId, Literal, VariableId};
use ov_data::{Dataset, InputSource, Result, Snapshot, WorkflowSource, error, usual_input};
use serde::Serialize;

use crate::definition::Predictions;
use crate::study::Study;

/// What to run a workflow with to see a sample in it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct SampleInputs {
    pub sample: SampleId,
    pub name: String,
    /// The image: the one the study inspected, or the first one.
    pub file: String,
    /// The workflow of the study; absent without a study.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub workflow: Option<String>,
    /// For inputs of that workflow. What the sample is known to be is never
    /// among them, unless the study itself gave it.
    pub inputs: BTreeMap<InterfaceId, Literal>,
    pub variables: BTreeMap<VariableId, Literal>,
    /// What a run would not have as the study had it, one sentence each.
    pub differs: Vec<String>,
}

fn text(path: PathBuf) -> String {
    let path = std::path::absolute(&path).unwrap_or(path);
    path.to_string_lossy().into_owned()
}

/// Of the draft or a version, for whichever workflow is at hand.
pub fn of_sample(snapshot: &Snapshot, sample: &SampleId) -> Result<SampleInputs> {
    let sample = snapshot.get(sample)?;
    let Some(image) = sample.image(None) else {
        return error("missing-image", "the sample has no image");
    };
    Ok(SampleInputs {
        file: text(snapshot.reader().verify_image(image)?),
        sample: sample.id.clone(),
        name: sample.name.clone(),
        workflow: None,
        inputs: BTreeMap::new(),
        variables: BTreeMap::new(),
        differs: Vec::new(),
    })
}

/// As the study inspected it, as far as its workflow can be opened so.
pub fn of_study(
    dataset: &Dataset,
    study: &Study,
    sample: &SampleId,
    level: u32,
) -> Result<SampleInputs> {
    let snapshot = study.snapshot(dataset)?;
    let record = study.record();
    let Predictions::Workflow { path, setup, .. } = &record.definition.predictions else {
        return error(
            "no-workflow",
            "the predictions of this study come from a file; no workflow made them",
        );
    };
    let mut answer = of_sample(&snapshot, sample)?;
    let sample = snapshot.get(sample)?;
    let mut source = WorkflowSource::load(&dataset.root().join(path))?;
    answer.workflow = source.link.path.take().map(|p| text(p.into()));
    // As the study wrote it down.
    source.link.path = Some(path.clone());
    let mut setup = setup.clone();
    let given = |s: &InputSource| !matches!(s, InputSource::Value { .. });
    if !setup.inputs.values().any(given) {
        let id = usual_input(&source.workflow, &setup)?;
        setup.inputs.insert(id, InputSource::Image { role: None });
    }
    for (id, from) in &setup.inputs {
        let declared = source.workflow.inputs.get(id);
        let value = match from {
            InputSource::Value { value } => Some(value.clone()),
            InputSource::Image { role } => {
                let Some(image) = sample.image(role.as_deref()) else {
                    return error("missing-image", "the sample has no such image");
                };
                let file = text(snapshot.reader().verify_image(image)?);
                answer.file.clone_from(&file);
                let by_name = declared.is_some_and(|i| i.ty.is(&core_types::STRING));
                by_name.then_some(Literal::String(file))
            }
            InputSource::Field { field } => match sample.metadata.get(field) {
                // The study left it at its default, too.
                None | Some(FieldValue::Unknown { .. }) => continue,
                Some(value) => Some(
                    serde_json::to_value(value)
                        .and_then(serde_json::from_value)
                        .map_err(|e| DataError::new("invalid-input", e.to_string()))?,
                ),
            },
            _ => None,
        };
        match value {
            Some(value) => {
                answer.inputs.insert(id.clone(), value);
            }
            None => answer.differs.push(format!(
                "The study gave `{id}` a picture or points, not a value one can write"
            )),
        }
    }
    answer.variables.clone_from(&setup.variables);
    for constant in &setup.constants {
        answer.differs.push(format!(
            "The study ran with another value of {}",
            constant.place()
        ));
    }
    let levels = record.definition.all_levels();
    let Some(level) = levels.get(level as usize) else {
        return error("unknown-level", "the study has no such condition");
    };
    if !level.recipe.steps.is_empty() {
        answer.differs.push(format!(
            "The study inspected a changed picture ({}); this is the original",
            level.name
        ));
    }
    let now = std::iter::once(source.link.clone()).chain(source.files(&setup, dataset.registry()));
    for link in now {
        let before = record.resources.iter().find(|r| r.path == link.path);
        if before.is_none_or(|b| b.checksum != link.checksum) {
            answer
                .differs
                .push(format!("{} was changed since the study", link.name));
        }
    }
    Ok(answer)
}
