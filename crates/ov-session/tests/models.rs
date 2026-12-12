//! Model management through the session (ADR 0057): a model file becomes
//! a verified model resource, a workflow references it at its exact version
//! and checksum, the references of a document are checked, a reference is
//! replaced by another version explicitly and undone, and a changed file is
//! reported instead of being used.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::Registry;
use ov_engine::Overwrite;
use ov_session::{ErrorView, Session, SessionError};
use serde_json::json;

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ai::AiExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn project(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ov-session-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for version in ["1.0.0", "2.0.0"] {
        std::fs::create_dir_all(dir.join("models").join(version)).unwrap();
    }
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/inference");
    for file in ["affine.exmodel.json", "bias.npy"] {
        std::fs::copy(examples.join(file), dir.join(file)).unwrap();
    }
    dir
}

fn code(error: &SessionError) -> String {
    ErrorView::from(error)
        .diagnostics
        .first()
        .map(|d| d.code.to_owned())
        .unwrap_or_default()
}

fn options(version: &str) -> serde_json::Value {
    json!({"id": "example.affine", "version": version, "task": "custom",
           "labels": ["a", "b", "c"], "licence": "Apache-2.0"})
}

#[test]
fn a_model_is_created_referenced_at_its_version_and_replaced_explicitly() {
    let dir = project("model-manager");
    let mut s = session();
    s.new_document();
    s.save(Some(&dir.join("inspect.ovflow.json"))).unwrap();

    // Preview, then create two versions from the same model file.
    let preview = s
        .preview_resource(
            "openvision.model",
            Path::new("affine.exmodel.json"),
            &options("1.0.0"),
        )
        .unwrap();
    assert_eq!(preview.details["version"], "1.0.0");
    assert!(!dir.join("models/1.0.0/affine.ovmodel.json").exists());
    let v1 = s
        .create_resource(
            Path::new("affine.exmodel.json"),
            &options("1.0.0"),
            Path::new("models/1.0.0/affine.ovmodel.json"),
            Overwrite::Refuse,
        )
        .unwrap();
    s.create_resource(
        Path::new("affine.exmodel.json"),
        &options("2.0.0"),
        Path::new("models/2.0.0/affine.ovmodel.json"),
        Overwrite::Refuse,
    )
    .unwrap();
    let error = s
        .create_resource(
            Path::new("affine.exmodel.json"),
            &options("2.0.0"),
            Path::new("models/2.0.0/affine.ovmodel.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&error), "resource-exists");

    // Referencing pins the version and the checksum.
    let reference = s
        .reference_resource(Path::new("models/1.0.0/affine.ovmodel.json"))
        .unwrap();
    let text = format!("{:?}", reference.commands);
    assert!(text.contains("1.0.0"), "{text}");
    assert!(
        text.contains(v1.summary.checksum.as_deref().unwrap()),
        "{text}"
    );
    s.transact(None, reference.commands.clone()).unwrap();
    let node = reference.node.clone();
    let uses = s.resource_uses();
    assert_eq!(uses.len(), 1);
    assert_eq!(uses[0].node, node);
    assert!(uses[0].error.is_none(), "{:?}", uses[0].error);
    assert!(uses[0].pins.iter().all(|p| p.matches), "{:?}", uses[0].pins);
    assert_eq!(uses[0].pins.len(), 2);
    s.run().unwrap();
    let report = format!("{:?}", s.last_run().unwrap().report.status);
    assert!(
        report.contains("Completed") || report.contains("Valid"),
        "{report}"
    );

    // Replacing is explicit, checked and one change that can be undone.
    let replace = s
        .replace_resource(None, &node, Path::new("models/2.0.0/affine.ovmodel.json"))
        .unwrap();
    s.transact(None, replace.commands).unwrap();
    let uses = s.resource_uses();
    assert_eq!(
        uses[0]
            .pins
            .iter()
            .find(|p| p.port.as_str() == "version")
            .unwrap()
            .pinned
            .as_deref(),
        Some("2.0.0")
    );
    s.undo().unwrap();
    let uses = s.resource_uses();
    assert_eq!(
        uses[0]
            .pins
            .iter()
            .find(|p| p.port.as_str() == "version")
            .unwrap()
            .pinned
            .as_deref(),
        Some("1.0.0")
    );

    // A file of another format is refused for the node.
    std::fs::write(dir.join("width.txt"), "12.5 ± 0.1\n").unwrap();
    s.create_resource(
        Path::new("width.txt"),
        &json!({}),
        Path::new("models/width.ovtolerance.json"),
        Overwrite::Refuse,
    )
    .unwrap();
    let error = s
        .replace_resource(None, &node, Path::new("models/width.ovtolerance.json"))
        .unwrap_err();
    assert_eq!(code(&error), "wrong-resource-format");

    // A model file changed after it was referenced is reported, not used.
    std::fs::write(dir.join("models/1.0.0/affine.exmodel.json"), "{}").unwrap();
    let uses = s.resource_uses();
    assert_eq!(uses[0].error.as_ref().unwrap().code, "checksum-mismatch");
    // A file replaced by another version is a pin mismatch.
    std::fs::copy(
        dir.join("models/2.0.0/affine.ovmodel.json"),
        dir.join("models/1.0.0/affine.ovmodel.json"),
    )
    .unwrap();
    std::fs::copy(
        dir.join("models/2.0.0/affine.exmodel.json"),
        dir.join("models/1.0.0/affine.exmodel.json"),
    )
    .unwrap();
    let uses = s.resource_uses();
    let version = uses[0]
        .pins
        .iter()
        .find(|p| p.port.as_str() == "version")
        .unwrap();
    assert!(!version.matches, "{version:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_starter_workflow_tries_a_resource_on_its_own() {
    let dir = project("starter");
    let mut s = session();
    s.new_document();
    s.save(Some(&dir.join("inspect.ovflow.json"))).unwrap();
    std::fs::write(dir.join("note.txt"), "Bore diameter\n12.5 ± 0.1\n").unwrap();
    // The example's preset (line 2) is an ordinary option set.
    let presets = &s
        .catalog()
        .resource_formats
        .iter()
        .find(|f| f.format.format == "example.tolerance")
        .unwrap()
        .format
        .source
        .clone()
        .unwrap()
        .presets;
    assert_eq!(presets[0].options, json!({"line": 2}));
    s.create_resource(
        Path::new("note.txt"),
        &presets[0].options,
        Path::new("models/bore.ovtolerance.json"),
        Overwrite::Refuse,
    )
    .unwrap();
    let starter = s
        .create_starter(
            Path::new("models/bore.ovtolerance.json"),
            Path::new("try_bore.ovflow.json"),
            Overwrite::Refuse,
        )
        .unwrap();
    let text = std::fs::read_to_string(&starter).unwrap();
    // Relative to the workflow; output types completed by the host.
    assert!(text.contains("\"models/bore.ovtolerance.json\""), "{text}");
    assert!(text.contains("\"core.bool\""), "{text}");
    let again = s
        .create_starter(
            Path::new("models/bore.ovtolerance.json"),
            Path::new("try_bore.ovflow.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&again), "workflow-exists");
    s.open(&starter).unwrap();
    let run = s.run().unwrap();
    let report = &run.report;
    let value = |id: &str| {
        format!(
            "{:?}",
            report.outputs[&ov_core::InterfaceId::new(id).unwrap()].value
        )
    };
    // measured defaults to 0: far below 12.5 ± 0.1.
    assert!(value("within").contains("false"), "{}", value("within"));
    assert!(
        value("deviation").contains("-12.5"),
        "{}",
        value("deviation")
    );

    // A model resource without postprocessing names no decoder to test.
    s.create_resource(
        Path::new("affine.exmodel.json"),
        &options("1.0.0"),
        Path::new("models/1.0.0/affine.ovmodel.json"),
        Overwrite::Refuse,
    )
    .unwrap();
    let none = s
        .create_starter(
            Path::new("models/1.0.0/affine.ovmodel.json"),
            Path::new("try_affine.ovflow.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&none), "no-postprocessing");
    assert!(!dir.join("try_affine.ovflow.json").exists());
}

#[test]
fn a_model_file_in_the_resource_folder_becomes_its_companion_unchanged() {
    let dir = project("in-place");
    let s = session();
    let folder = dir.join("models").join("1.0.0");
    for file in ["affine.exmodel.json", "bias.npy"] {
        std::fs::copy(dir.join(file), folder.join(file)).unwrap();
    }
    // The source is the companion itself: identical, so no conflict.
    let info = s
        .create_resource(
            &folder.join("affine.exmodel.json"),
            &options("1.0.0"),
            &folder.join("affine.ovmodel.json"),
            Overwrite::Refuse,
        )
        .unwrap();
    assert_eq!(info.files.len(), 3, "{info:?}");
    assert_eq!(
        std::fs::read(folder.join("bias.npy")).unwrap(),
        std::fs::read(dir.join("bias.npy")).unwrap()
    );
    // A file of the same name with other content is still a conflict, and
    // so is the main file.
    let other = dir.join("models").join("2.0.0");
    std::fs::write(other.join("bias.npy"), b"not the bias").unwrap();
    let refused = s
        .create_resource(
            &dir.join("affine.exmodel.json"),
            &options("2.0.0"),
            &other.join("affine.ovmodel.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&refused), "resource-exists");
    assert_eq!(
        std::fs::read(other.join("bias.npy")).unwrap(),
        b"not the bias"
    );
    let again = s
        .create_resource(
            &folder.join("affine.exmodel.json"),
            &options("1.0.0"),
            &folder.join("affine.ovmodel.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&again), "resource-exists");
}
