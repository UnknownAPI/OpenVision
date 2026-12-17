//! What a project is called, new projects from templates, files moved between
//! the folders of a project, and pretrained models fetched on purpose: through
//! the operations the command line, MCP and the desktop share.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::Registry;
use ov_core::data::DataError;
use ov_workbench::{Downloads, Request, Workbench};
use serde_json::{Value, json};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("ov-projects-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
    fn path(&self, name: &str) -> PathBuf {
        name.split('/').fold(self.0.clone(), |p, part| p.join(part))
    }
    fn text(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
    fn write(&self, name: &str, content: &[u8]) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry.load(&ov_learn::LearnExtension).unwrap();
    Arc::new(registry)
}

fn ask_with(bench: &Workbench, request: Value) -> Result<Value, DataError> {
    let request: Request = serde_json::from_value(request).unwrap();
    ov_data::unwatched(|watch| bench.ask(request, watch))
}

fn ask(request: Value) -> Result<Value, DataError> {
    ask_with(&Workbench::new(registry()), request)
}

fn code(result: Result<Value, DataError>) -> String {
    result.unwrap_err().code
}

#[test]
fn a_folder_becomes_a_project_with_a_name_a_person_can_change() {
    let folder = Folder::new("identity");
    let at = folder.text("");
    assert_eq!(
        ask(json!({"op": "project_identity", "folder": at})).unwrap(),
        Value::Null,
        "a folder is no project until it is opened as one"
    );
    let made = ask(json!({"op": "project_describe", "folder": at})).unwrap();
    let name = folder.0.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(made["name"], json!(name), "named after its folder");
    assert_eq!(made["format"], "openvision.project");
    assert_eq!(made["format_version"], 1);
    let created = made["created"].as_str().unwrap().to_owned();
    assert!(created.ends_with('Z') && created.len() == 24, "{created}");

    let renamed = ask(json!({
        "op": "project_describe", "folder": at,
        "name": "  Station A ", "description": "Brackets after pressing"
    }))
    .unwrap();
    assert_eq!(renamed["name"], "Station A");
    assert_eq!(renamed["description"], "Brackets after pressing");
    assert_eq!(renamed["created"], json!(created), "it was made once");
    let read = ask(json!({"op": "project_identity", "folder": at})).unwrap();
    assert_eq!(read, renamed);
    // Only what is given changes.
    let described =
        ask(json!({"op": "project_describe", "folder": at, "description": ""})).unwrap();
    assert_eq!(described["name"], "Station A");
    assert!(described.get("description").is_none());

    // Semantic and stable: nothing of a machine or a window, the same bytes
    // for the same identity.
    let text = folder.read("openvision.project.json");
    let at_key = |key: &str| text.find(&format!("\"{key}\":")).unwrap();
    let order: Vec<usize> = ["format", "format_version", "name", "created"]
        .map(at_key)
        .to_vec();
    assert!(order.is_sorted(), "{text}");
    assert!(!text.contains("description") && !text.contains("template"));
    assert!(text.ends_with('\n'));

    for bad in ["", "   ", "a\nb"] {
        let refused = ask(json!({"op": "project_describe", "folder": at, "name": bad}));
        assert_eq!(code(refused), "invalid-name", "{bad:?}");
    }
    assert_eq!(
        ask(json!({"op": "project_identity", "folder": at})).unwrap(),
        described
    );

    // The identity is the project's title, not one of its files.
    let page = ask(json!({"op": "project", "folder": at})).unwrap();
    assert_eq!(page["total"], 0, "{page}");

    // A newer version is not read as if it were this one, and not overwritten.
    let newer = text.replace("\"format_version\": 1", "\"format_version\": 2");
    folder.write("openvision.project.json", newer.as_bytes());
    assert_eq!(
        code(ask(json!({"op": "project_identity", "folder": at}))),
        "newer-format"
    );
    let refused = ask(json!({"op": "project_describe", "folder": at, "name": "B"}));
    assert_eq!(code(refused), "newer-format");
    assert_eq!(folder.read("openvision.project.json"), newer);
    let missing = folder.text("nothing-here");
    assert_eq!(
        code(ask(json!({"op": "project_identity", "folder": missing}))),
        "not-found"
    );
}

#[test]
fn a_new_project_is_made_from_a_template_of_ordinary_files() {
    let folder = Folder::new("templates");
    let templates = ask(json!({"op": "project_templates"})).unwrap();
    let ids: Vec<&str> = (templates.as_array().unwrap().iter())
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids[0], "openvision.project.empty");
    for wanted in [
        "openvision.example.part-check",
        "openvision.example.precision",
    ] {
        assert!(ids.contains(&wanted), "{ids:?}");
    }
    assert!(
        !ids.contains(&"openvision.example.pcb"),
        "an example that needs a download is no template"
    );

    let station = folder.text("station-a");
    let made = ask(json!({
        "op": "project_create", "template": "openvision.example.part-check",
        "folder": station, "name": "Station A", "description": "Parts on the belt"
    }))
    .unwrap();
    assert_eq!(made["identity"]["name"], "Station A");
    assert_eq!(
        made["identity"]["template"],
        "openvision.example.part-check"
    );
    let written: Vec<&str> = (made["written"].as_array().unwrap().iter())
        .map(|w| w.as_str().unwrap())
        .collect();
    assert!(written.contains(&"part_check.ovflow.json"), "{written:?}");
    assert!(
        made["open"]
            .as_str()
            .unwrap()
            .ends_with("part_check.ovflow.json")
    );
    // Ordinary resources: the index reads them like any other, nothing is
    // missing, and the workflow is like the example's.
    let all = ask(json!({"op": "project", "folder": station})).unwrap();
    assert!(all["total"].as_u64().unwrap() >= 3, "{all}");
    for entry in all["entries"].as_array().unwrap() {
        let references = entry["references"].as_array().unwrap();
        assert!(
            references
                .iter()
                .all(|r| r["missing"] == false && r.get("outside").is_none()),
            "{entry}"
        );
    }
    let original = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/vision-studio/part_check.ovflow.json"),
    )
    .unwrap();
    assert_eq!(
        std::fs::read(folder.path("station-a/part_check.ovflow.json")).unwrap(),
        original
    );
    let identity = ask(json!({"op": "project_identity", "folder": station})).unwrap();
    assert_eq!(identity, made["identity"]);

    // A project needs a folder of its own; a refused one leaves nothing behind.
    let again = ask(json!({
        "op": "project_create", "template": "openvision.project.empty",
        "folder": station, "name": "Other"
    }));
    assert_eq!(code(again), "folder-not-empty");
    let kept = ask(json!({"op": "project_identity", "folder": station})).unwrap();
    assert_eq!(kept, identity, "the project that is there stays as it is");
    let unknown = folder.text("unknown");
    let refused = ask(json!({
        "op": "project_create", "template": "openvision.example.none",
        "folder": unknown, "name": "X"
    }));
    assert_eq!(code(refused), "unknown-template");
    let unnamed = ask(json!({
        "op": "project_create", "template": "openvision.project.empty",
        "folder": unknown, "name": " "
    }));
    assert_eq!(code(unnamed), "invalid-name");
    assert!(!folder.path("unknown").exists());

    let empty = folder.text("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let made = ask(json!({
        "op": "project_create", "template": "openvision.project.empty",
        "folder": empty, "name": "Empty"
    }))
    .unwrap();
    assert_eq!(made["written"], json!([]));
    let files: Vec<_> = std::fs::read_dir(&empty)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(files, ["openvision.project.json"]);
}

/// Moving a file into another folder of the project, as a drag in the
/// Project Explorer does: what names it is changed with it, and nothing goes
/// outside the project.
#[test]
fn a_file_moved_to_another_folder_is_still_found_by_what_names_it() {
    let folder = Folder::new("move");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/foreground-ratio");
    let flow = std::fs::read(example.join("foreground_ratio.ovflow.json")).unwrap();
    folder.write("part.ovflow.json", &flow);
    folder.write(
        "sample.ppm",
        &std::fs::read(example.join("sample.ppm")).unwrap(),
    );
    folder.write(
        "part.ovflow.layout.json",
        br#"{"format": "openvision.layout", "format_version": 1, "run_inputs": {"image_path": "sample.ppm"}}"#,
    );
    std::fs::create_dir_all(folder.path("images")).unwrap();
    let at = folder.text("");
    ask(json!({"op": "project_describe", "folder": at})).unwrap();
    let identity = folder.read("openvision.project.json");

    let plan = ask(json!({
        "op": "project_rename", "folder": at, "path": "sample.ppm",
        "to": "images/sample.ppm", "preview": true
    }))
    .unwrap();
    assert_eq!(plan["refused"], json!([]), "{plan}");
    assert_eq!(plan["changes"][0]["path"], "part.ovflow.json");
    assert!(
        folder.path("sample.ppm").exists(),
        "a preview moves nothing"
    );
    let done = ask(json!({
        "op": "project_rename", "folder": at, "path": "sample.ppm", "to": "images/sample.ppm"
    }))
    .unwrap();
    assert_eq!(done["done"], true);
    assert!(folder.path("images/sample.ppm").exists() && !folder.path("sample.ppm").exists());
    assert!(
        folder
            .read("part.ovflow.layout.json")
            .contains("\"images/sample.ppm\"")
    );
    let missing = ask(json!({"op": "project", "folder": at, "query": {"problems": true}})).unwrap();
    assert_eq!(missing["total"], 0, "{missing}");
    assert_eq!(
        folder.read("openvision.project.json"),
        identity,
        "the identity stays as it is"
    );

    // Never outside the project, and never in place of another file.
    for to in [
        "../sample.ppm",
        "/sample.ppm",
        "C:/sample.ppm",
        "images/../../sample.ppm",
    ] {
        let refused = ask(json!({
            "op": "project_rename", "folder": at, "path": "images/sample.ppm", "to": to, "preview": true
        }))
        .unwrap();
        assert_eq!(
            refused["refused"][0]["code"], "invalid-name",
            "{to}: {refused}"
        );
    }
    folder.write("other.ppm", b"P5 1 1 255 x");
    let taken = ask(json!({
        "op": "project_rename", "folder": at, "path": "other.ppm", "to": "images/sample.ppm"
    }))
    .unwrap();
    assert_eq!(taken["refused"][0]["code"], "file-exists");
    assert_eq!(taken["done"], false);
}

fn sha256(bytes: &[u8]) -> String {
    ov_data::digest(bytes)
}

fn url_of(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

fn manifest(files: &[(&str, &Path, &[u8])], model: Option<(&str, &[u8])>) -> String {
    let files: Vec<Value> = (files.iter())
        .map(|(name, source, bytes)| {
            json!({"name": name, "url": url_of(source), "size": bytes.len(), "sha256": sha256(bytes)})
        })
        .collect();
    let mut artifact = json!({
        "id": "tiny-model", "role": "pretrained-verification", "task": "classification",
        "name": "A tiny model", "origin": "Made by the test.", "licence": "apache-2.0",
        "files": files,
    });
    if let Some((path, bytes)) = model {
        artifact["model"] = json!(path);
        artifact["model_sha256"] = json!(sha256(bytes));
    }
    json!({
        "format": "openvision.model-fixtures", "format_version": 1,
        "artifacts": [artifact, {"id": "a-picture", "role": "verification-image", "name": "x", "licence": "CC0", "files": []}],
    })
    .to_string()
}

#[test]
fn a_pretrained_model_is_fetched_only_as_agreed_and_only_as_pinned() {
    let folder = Folder::new("download");
    let source = folder.path("source");
    folder.write("source/model.onnx", b"not really a model");
    folder.write("source/labels.txt", b"cat\ndog\n");
    let bench =
        |text: String| Workbench::new(registry()).offering(Downloads::from_json(&text).unwrap());
    let good = bench(manifest(
        &[
            (
                "model.onnx",
                &source.join("model.onnx"),
                b"not really a model",
            ),
            ("labels.txt", &source.join("labels.txt"), b"cat\ndog\n"),
        ],
        Some(("model.onnx", b"not really a model")),
    ));

    // What is offered says everything one agrees to; images are not models.
    let offers = ask_with(&good, json!({"op": "downloads"})).unwrap();
    assert_eq!(offers.as_array().unwrap().len(), 1, "{offers}");
    let offer = &offers[0];
    assert_eq!(offer["licence"], "apache-2.0");
    assert_eq!(offer["files"][0]["bytes"], 18);
    assert_eq!(
        offer["files"][0]["sha256"],
        json!(sha256(b"not really a model"))
    );
    assert!(
        offer["files"][0]["url"]
            .as_str()
            .unwrap()
            .starts_with("file://")
    );

    let to = folder.text("project/pretrained/tiny-model");
    let unconfirmed = ask_with(
        &good,
        json!({"op": "download", "id": "tiny-model", "folder": to, "licence": ""}),
    );
    assert_eq!(code(unconfirmed), "licence-not-confirmed");
    assert!(
        !folder.path("project").exists(),
        "nothing happens without the licence"
    );
    let unknown = ask_with(
        &good,
        json!({"op": "download", "id": "other", "folder": to, "licence": "apache-2.0"}),
    );
    assert_eq!(code(unknown), "unknown-download");

    let done = ask_with(
        &good,
        json!({"op": "download", "id": "tiny-model", "folder": to, "licence": "apache-2.0"}),
    )
    .unwrap();
    assert_eq!(done["fetched"], json!(["model.onnx", "labels.txt"]));
    assert!(done["model"].as_str().unwrap().ends_with("model.onnx"));
    assert_eq!(
        folder.read("project/pretrained/tiny-model/labels.txt"),
        "cat\ndog\n"
    );
    let again = ask_with(
        &good,
        json!({"op": "download", "id": "tiny-model", "folder": to, "licence": "apache-2.0"}),
    )
    .unwrap();
    assert_eq!(
        again["kept"],
        json!(["model.onnx", "labels.txt"]),
        "what is there and right is kept"
    );
    assert_eq!(again["fetched"], json!([]));

    // A source that is not what was pinned: refused, and nothing of it stays.
    folder.write("source/changed.onnx", b"not really a model!");
    let changed = bench(manifest(
        &[(
            "model.onnx",
            &source.join("changed.onnx"),
            b"not really a model",
        )],
        None,
    ));
    let to = folder.text("project/pretrained/changed");
    let refused = ask_with(
        &changed,
        json!({"op": "download", "id": "tiny-model", "folder": to, "licence": "apache-2.0"}),
    );
    let error = refused.unwrap_err();
    assert_eq!(error.code, "integrity-mismatch", "{}", error.message);
    let left: Vec<_> = std::fs::read_dir(folder.path("project/pretrained/changed"))
        .unwrap()
        .flatten()
        .collect();
    assert!(left.is_empty(), "{left:?}");
    // The same size and another content is refused all the same.
    folder.write("source/same-size.onnx", b"not really a mode!");
    let same = bench(manifest(
        &[(
            "model.onnx",
            &source.join("same-size.onnx"),
            b"not really a model",
        )],
        None,
    ));
    let refused = ask_with(
        &same,
        json!({"op": "download", "id": "tiny-model", "folder": to, "licence": "apache-2.0"}),
    );
    assert_eq!(code(refused), "integrity-mismatch");
    assert!(
        !folder
            .path("project/pretrained/changed/model.onnx")
            .exists()
    );

    // The manifest of the repository is read whole, and every model in it has
    // a licence, a source, sizes and digests.
    let offers = ask(json!({"op": "downloads"})).unwrap();
    let offers = offers.as_array().unwrap();
    assert!(offers.len() >= 5, "{}", offers.len());
    for offer in offers {
        assert!(!offer["licence"].as_str().unwrap().is_empty());
        for file in offer["files"].as_array().unwrap() {
            assert!(
                file["url"].as_str().unwrap().starts_with("https://"),
                "{file}"
            );
            assert_eq!(file["sha256"].as_str().unwrap().len(), 64);
            assert!(file["bytes"].as_u64().unwrap() > 0);
        }
    }
    assert!(Downloads::from_json(r#"{"format": "other", "artifacts": []}"#).is_err());
}
