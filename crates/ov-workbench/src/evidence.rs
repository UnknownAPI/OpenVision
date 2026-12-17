//! Recorded runs in files.

use std::collections::BTreeMap;
use std::path::Path;

use ov_core::{InterfaceId, Value};
use ov_data::{Result, Watch, error};
use ov_engine::recording::{Configuration, LeftOut, RecordedFile};
use ov_engine::{Moment, RecordedOutput, Recording, RecordingPolicy, ValueDifference};
use ov_session::RunRequest;
use serde::Serialize;

use crate::{RunValues, Workbench, io, refused};

/// A recording without its events and values, which are asked for apart.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct RecordingView {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created: u64,
    pub workflow: String,
    pub content_hash: String,
    pub versions: BTreeMap<String, String>,
    pub configuration: Configuration,
    pub files: Vec<RecordedFile>,
    pub status: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duration_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub diagnostics: Vec<serde_json::Value>,
    pub outputs: BTreeMap<InterfaceId, RecordedOutput>,
    pub events: usize,
    /// The path of the innermost node that failed first.
    pub first_failure: Option<String>,
    pub policy: RecordingPolicy,
    pub left_out: LeftOut,
}

impl RecordingView {
    pub fn of(recording: &Recording) -> Self {
        Self {
            created: recording.created,
            workflow: recording.workflow.name.clone(),
            content_hash: recording.content_hash.clone(),
            versions: recording.versions.clone(),
            configuration: recording.configuration.clone(),
            files: recording.files.clone(),
            status: recording.status.clone(),
            duration_ns: recording.duration_ns,
            diagnostics: recording.diagnostics.clone(),
            outputs: recording.outputs.clone(),
            events: recording.events.len(),
            first_failure: (recording.next_failure(None))
                .and_then(|id| recording.events.get(id))
                .map(|event| event.path.clone()),
            policy: recording.policy.clone(),
            left_out: recording.left_out,
        }
    }
}

impl Workbench {
    pub(crate) fn recording(&self, folder: &str) -> Result<Recording> {
        let folder = Path::new(folder);
        Recording::open(folder, &self.registry).map_err(io(folder))
    }

    pub(crate) fn record(
        &self,
        workflow: &str,
        to: &str,
        values: &RunValues,
        policy: RecordingPolicy,
        watch: &Watch<'_>,
    ) -> Result<RecordingView> {
        let mut session = self.open(workflow)?;
        let request = RunRequest {
            inputs: values.inputs.clone(),
            variables: values.variables.clone(),
            budget: self.budget().clone(),
            cancel: Some(watch.cancel.clone()),
            record: Some(policy),
            ..RunRequest::default()
        };
        let job = session.begin_run_with(&request).map_err(|e| refused(&e))?;
        let mut outcome = job.execute();
        let Some(recording) = outcome.recording() else {
            return error("internal", "the run was not recorded");
        };
        // A run that was stopped is no evidence of anything: nothing is kept.
        if watch.cancel.is_cancelled() {
            return error("cancelled", "the recording was stopped; nothing was kept");
        }
        recording.save(Path::new(to)).map_err(io(Path::new(to)))?;
        Ok(RecordingView::of(&recording))
    }

    pub(crate) fn moment(&self, folder: &str, at: Option<&str>) -> Result<Moment> {
        let recording = self.recording(folder)?;
        let event = match at {
            None => match recording.next_failure(None) {
                Some(event) => event,
                None => return error("no-failure", "nothing failed in this run: name an event"),
            },
            Some(at) => {
                let by_path = recording.events.iter().position(|e| e.path == at);
                match by_path.or_else(|| at.parse().ok()) {
                    Some(event) => event,
                    None => return error("unknown-event", format!("there is no event `{at}`")),
                }
            }
        };
        recording.at(event).map_or_else(
            || error("unknown-event", format!("there is no event {event}")),
            Ok,
        )
    }

    /// Files are read where they lie now: in the nearest folder above the
    /// recording that has every file the run read.
    pub(crate) fn repeat(&self, folder: &str, watch: &Watch<'_>) -> Result<Vec<ValueDifference>> {
        let recording = self.recording(folder)?;
        let has_all =
            |place: &&Path| (recording.files.iter()).all(|file| place.join(&file.path).is_file());
        let whole = std::path::absolute(folder).map_err(io(Path::new(folder)))?;
        let Some(place) = whole.ancestors().skip(1).find(has_all) else {
            return error(
                "files-missing",
                "no folder above the recording has the files the run read",
            );
        };
        match recording.again(&self.registry, place, watch.cancel.clone()) {
            Ok(again) => Ok(recording.differences(&again)),
            Err(e) => error("cannot-repeat", e.to_string()),
        }
    }
}

/// Writes the pixels of a value to a new PNG file.
pub(crate) fn save_image(value: &Value, to: &str) -> Result<()> {
    use std::io::Write as _;
    let Value::Image(image) = value else {
        return error("not-an-image", "the node made no image");
    };
    let bytes = ov_data::encode_png(image)?;
    let path = Path::new(to);
    let file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(path);
    file.and_then(|mut file| file.write_all(&bytes))
        .map_err(io(path))
}
