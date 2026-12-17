//! `openvision-studio --check <workflow>`: runs a saved workflow once,
//! without a window, through the session the application uses (the same
//! registry, extensions and resources as [`crate::run`], so ONNX Runtime is
//! found beside the executable and OpenCV is what the build linked), and
//! prints exactly one JSON document on standard output, like `ov run --json`
//! (docs/machine-interface.md): the run report with `schema`
//! `openvision.desktop-check` and `schema_version`. Exit code 0 when the run
//! completed, 1 when it did not, 2 when it could not be carried out (bad
//! arguments, an unreadable or invalid workflow).
//!
//! It exists so that a release package can show that the application itself
//! runs workflows with its bundled libraries (docs/releasing.md). It takes one
//! workflow path and nothing else: no inputs, no commands, no network.
//!
//! A release build on Windows is a GUI program without a console: the
//! document is written to standard output when that is redirected (a pipe or
//! a file), as the smoke tests do.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use ov_session::{ErrorView, RunRequest, Session};
use serde_json::{Value, json};

const SCHEMA: &str = "openvision.desktop-check";
const SCHEMA_VERSION: u32 = 1;

/// The check, when the command line asks for it (`--check` first); `None`
/// starts the application as usual.
pub fn from_args() -> Option<ExitCode> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().map(|a| a == "--check") != Some(true) {
        return None;
    }
    Some(match args.as_slice() {
        [_, workflow] => check(Path::new(workflow)),
        _ => fail(
            "invalid-arguments",
            "usage: openvision-studio --check <workflow>",
            Vec::new(),
        ),
    })
}

fn check(path: &Path) -> ExitCode {
    // As `crate::run` builds the application's session.
    ov_core::threads::set_reserved(1);
    let installed = ov_train::service::Installed::find();
    let registry = match crate::build_registry(&installed) {
        Ok(registry) => Arc::new(registry),
        Err(error) => return fail("registry", &error.to_string(), Vec::new()),
    };
    let mut session = Session::new(registry);
    session.set_resources(ov_core::Resources::new().with(ov_ext_example::Journal::new()));

    if let Err(error) = session.open(path) {
        return failed_session(&error);
    }
    let job = match session.begin_run_with(&RunRequest::default()) {
        Ok(job) => job,
        Err(error) => return failed_session(&error),
    };
    let outcome = job.execute();
    let view = match session.finish_run(outcome) {
        Ok(view) => view,
        Err(error) => return failed_session(&error),
    };
    let completed = view.report.status == ov_engine::RunStatus::Completed;
    match serde_json::to_value(&view.report) {
        Ok(Value::Object(mut document)) => {
            document.insert("schema".into(), SCHEMA.into());
            document.insert("schema_version".into(), SCHEMA_VERSION.into());
            document.insert("workflow".into(), path.display().to_string().into());
            emit(&Value::Object(document));
            if completed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Ok(_) => fail(
            "internal",
            "the run report is not a JSON object",
            Vec::new(),
        ),
        Err(error) => fail("internal", &error.to_string(), Vec::new()),
    }
}

fn failed_session(error: &ov_session::SessionError) -> ExitCode {
    let view = ErrorView::from(error);
    let diagnostics = serde_json::to_value(&view.diagnostics)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    fail(&view.kind, &view.message, diagnostics)
}

/// An `openvision.error` document, exit code 2.
fn fail(code: &str, message: &str, diagnostics: Vec<Value>) -> ExitCode {
    let mut error = json!({ "code": code, "message": message });
    if !diagnostics.is_empty() {
        error["diagnostics"] = Value::Array(diagnostics);
    }
    emit(&json!({ "schema": "openvision.error", "schema_version": 1, "error": error }));
    eprintln!("error: {message}");
    ExitCode::from(2)
}

fn emit(document: &Value) {
    let text = serde_json::to_string_pretty(document).unwrap_or_else(|_| "{}".into());
    let mut out = std::io::stdout().lock();
    // Without a standard output (a GUI start without redirection) there is
    // nobody to tell; the exit code still says it.
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_example_workflow_runs_through_the_application_session() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let workflow =
            root.join("examples/dimensional-inspection/dimensional_inspection.ovflow.json");
        assert_eq!(check(&workflow), ExitCode::SUCCESS);
    }

    #[test]
    fn a_missing_workflow_is_not_carried_out() {
        assert_eq!(
            check(Path::new("no/such/workflow.ovflow.json")),
            ExitCode::from(2)
        );
    }
}
