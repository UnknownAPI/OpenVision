//! Persistent resources through the session (ADR 0042): a trained pattern
//! model saved from a run, the file checked, referenced from a document by
//! its loader node and used without training again.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::{NodeId, PortId, Registry, ValueSummary};
use ov_engine::Overwrite;
use ov_session::{ErrorView, Session, SessionError};

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn project(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ov-session-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let examples =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/industrial-localization");
    for file in ["train_bracket.ovflow.json", "reference.pgm"] {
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

fn checksum(summary: &ValueSummary) -> String {
    let text = format!("{summary:?}");
    let after = &text[text.find("checksum").expect("a checksum field") + "checksum".len()..];
    let chars: Vec<char> = after.chars().collect();
    chars
        .windows(16)
        .find(|w| w.iter().all(char::is_ascii_hexdigit))
        .map(|w| w.iter().collect())
        .expect("16 hex digits")
}

#[test]
fn a_model_is_saved_from_a_run_and_used_again_after_reopening() {
    let dir = project("resource-roundtrip");
    let (train, model) = (NodeId::new("train").unwrap(), PortId::new("model").unwrap());

    let mut s = session();
    s.open(&dir.join("train_bracket.ovflow.json")).unwrap();
    // Nothing to save before a run.
    let error = s
        .export_output(
            train.as_str(),
            &model,
            Path::new("b.ovpattern.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&error), "resource-unavailable");

    let run = s.run().unwrap();
    let view = run.node_outputs[&train]
        .iter()
        .find(|o| o.port == model)
        .unwrap();
    assert_eq!(view.resource.as_deref(), Some("openvision.pattern"));
    let trained = checksum(&view.value);

    // Relative to the workflow's folder.
    let info = s
        .export_output(
            train.as_str(),
            &model,
            Path::new("bracket.ovpattern.json"),
            Overwrite::Refuse,
        )
        .unwrap();
    assert_eq!(info.files.len(), 2);
    assert_eq!(info.files[0], dir.join("bracket.ovpattern.json"));
    assert_eq!(info.summary.checksum.as_deref(), Some(trained.as_str()));
    let error = s
        .export_output(
            train.as_str(),
            &model,
            Path::new("bracket.ovpattern.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&error), "resource-exists");
    s.export_output(
        train.as_str(),
        &model,
        Path::new("bracket.ovpattern.json"),
        Overwrite::Replace,
    )
    .unwrap();
    // A node output that is not a resource cannot be saved.
    let error = s
        .export_output(
            train.as_str(),
            &PortId::new("nothing").unwrap(),
            Path::new("x.ovpattern.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(code(&error), "resource-unavailable");

    // Close, reopen in a new session, reference the file, run: the same
    // model, without training.
    drop(s);
    let mut s = session();
    s.open(&dir.join("train_bracket.ovflow.json")).unwrap();
    s.new_document();
    let error = s
        .export_output(
            train.as_str(),
            &model,
            Path::new("c.ovpattern.json"),
            Overwrite::Refuse,
        )
        .unwrap_err();
    assert_eq!(
        code(&error),
        "resource-unavailable",
        "released with the document"
    );
    s.open(&dir.join("train_bracket.ovflow.json")).unwrap();
    let reference = s
        .reference_resource(Path::new("bracket.ovpattern.json"))
        .unwrap();
    assert_eq!(reference.path, "bracket.ovpattern.json");
    assert_eq!(reference.node.as_str(), "bracket_model");
    assert_eq!(
        reference.info.summary.checksum.as_deref(),
        Some(trained.as_str())
    );
    let revision = s.revision();
    s.transact(Some(revision), reference.commands.clone())
        .unwrap();
    assert_eq!(s.revision(), revision + 1, "one change");
    let run = s.run().unwrap();
    let loaded = run.node_outputs[&reference.node]
        .iter()
        .find(|o| o.port == model)
        .unwrap();
    assert_eq!(checksum(&loaded.value), trained);
    // A second reference gets its own node.
    let again = s
        .reference_resource(Path::new("bracket.ovpattern.json"))
        .unwrap();
    assert_eq!(again.node.as_str(), "bracket_model_2");

    // A changed file is refused when checked.
    let path = dir.join("bracket.ovpattern.json");
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace(&trained, "0000000000000000");
    std::fs::write(&path, text).unwrap();
    let error = s.inspect_resource(&path).unwrap_err();
    assert_eq!(code(&error), "checksum-mismatch");
    let error = s
        .reference_resource(&dir.join("absent.ovpattern.json"))
        .unwrap_err();
    assert_eq!(code(&error), "resource-not-found");
    let _ = std::fs::remove_dir_all(&dir);
}
