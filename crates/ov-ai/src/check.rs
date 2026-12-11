//! Whether a model can run on a backend and device, without running it
//! (`ov backends --check`): the model is read and verified as a workflow
//! would read it, the backend chosen, the device taken exactly as named
//! (no fallback) and a session prepared there.

use std::path::Path;

use ov_core::inference::{DevicePolicy, choose_device, contained};
use ov_core::serde_json::{self, Value as Json, json};
use ov_core::{InferenceBackends, InferenceError, SessionOptions};

use crate::{ModelValue, read_model};

/// The answer of [`check_model`]. `compatible` false with a `code` is a
/// "no" (the device is missing, the backend refuses the model there, its
/// schema changed); an `Err` means the question could not be answered
/// (the model is unreadable or corrupted, no backend reads it).
pub fn check_model(
    path: &Path,
    backend: &str,
    device: &str,
    backends: &InferenceBackends,
) -> Result<Json, InferenceError> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (artifact, record) = if name.ends_with(".ovmodel.json") {
        let read = ov_core::read_resource(&crate::resource::format(), path)
            .map_err(|e| InferenceError::new(e.code, e.message))?;
        let model = read
            .value
            .downcast_ref::<ModelValue>()
            .cloned()
            .ok_or_else(|| InferenceError::new("invalid-model-file", "the file gave no model"))?;
        (model.artifact, model.record)
    } else {
        (read_model(path, "", backends)?, None)
    };
    let chosen = backends.select(backend, &artifact.format)?;
    let b = chosen.backend.clone();
    let mut answer = json!({
        "model": path.display().to_string(),
        "format": artifact.format,
        "checksum": artifact.checksum,
        "backend": chosen.description.id,
        "backend_version": chosen.description.version,
        "device": device,
    });
    if let Some(r) = &record {
        answer["id"] = json!(r.id);
        answer["version"] = json!(r.version);
    }
    let no = |mut answer: Json, e: InferenceError| {
        answer["compatible"] = json!(false);
        answer["code"] = json!(e.code);
        answer["message"] = json!(e.message);
        Ok(answer)
    };
    let devices = contained("devices", || b.devices())?;
    let choice = match choose_device(&devices, &DevicePolicy::Exact(device.to_string())) {
        Ok(c) => c,
        Err(e) => return no(answer, InferenceError::new(e.code, e.message)),
    };
    let options = SessionOptions {
        device: choice.device.to_string(),
        threads: 0,
        extra: Default::default(),
    };
    let session = match contained("prepare", || b.prepare(&artifact, &options)).and_then(|r| r) {
        Ok(s) => s,
        Err(e) => return no(answer, e),
    };
    let schema = serde_json::to_value(session.schema()).unwrap_or_default();
    if let Some(r) = &record
        && !r.schema.is_null()
        && (schema["inputs"] != r.schema["inputs"] || schema["outputs"] != r.schema["outputs"])
    {
        return no(
            answer,
            InferenceError::new(
                "model-schema-changed",
                "the backend reads other inputs or outputs than when the model was described",
            ),
        );
    }
    let execution = session.execution();
    answer["compatible"] = json!(true);
    answer["device"] = json!(execution.device);
    answer["provider"] = json!(execution.provider);
    answer["notes"] = json!(execution.notes);
    answer["model_schema"] = schema;
    Ok(answer)
}
