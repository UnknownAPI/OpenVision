//! What OpenVision teaches is true of OpenVision: every entry names nodes,
//! ports and codes that exist, every demonstration runs, every example opens
//! and runs as it is copied, and the tutorial can be done as it says.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::learning::{
    Goal, LearningContribution, LearningEntry, LearningKind, ParameterNote, Tutorial, TutorialStep,
};
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, NodeTypeId, Registrar, Registry, RegistryError,
    SDK_VERSION, Version,
};
use ov_engine::RunStatus;
use ov_session::{EditCommand, Session, learn};
use serde_json::{Value, json};

fn registry() -> Registry {
    let mut r = Registry::with_core().unwrap();
    r.load(&ov_std::StdExtension).unwrap();
    r.load(&ov_ext_example::ExampleExtension).unwrap();
    r.load(&ov_ext_example::ExampleSpatialExtension).unwrap();
    r.load(&ov_calib::CalibrationExtension).unwrap();
    r.load(&ov_opencv::OpenCvExtension).unwrap();
    r.load(&ov_codes::CodesExtension).unwrap();
    r.load(&ov_ai::AiExtension).unwrap();
    r.load(&ov_learn::LearnExtension).unwrap();
    r
}

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("ov-learning-{name}-{}", std::process::id());
        let at = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&at);
        Self(at)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Whether a source file of the workspace writes `"code"`.
fn sources() -> String {
    fn read(folder: &Path, into: &mut String) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                read(&path, into);
            } else if path.extension().is_some_and(|e| e == "rs") {
                into.push_str(&std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    let mut all = String::new();
    for krate in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap() {
        let src = krate.unwrap().path().join("src");
        if src.is_dir() {
            read(&src, &mut all);
        }
    }
    all
}

#[test]
fn everything_that_is_named_exists() {
    let registry = registry();
    let source = sources();
    let mut wrong = Vec::new();
    for (c, _) in registry.learning() {
        let e = &c.entry;
        let goals = e
            .tutorial
            .iter()
            .flat_map(|t| &t.steps)
            .flat_map(|s| &s.goals);
        let in_goals = goals.flat_map(|g| match g {
            Goal::Connected { from, to } => vec![from, to],
            Goal::Node { node }
            | Goal::Value { node, .. }
            | Goal::Published { node }
            | Goal::Succeeded { node }
            | Goal::Shown { node } => vec![node],
            Goal::Decided { .. } | Goal::Saved {} => vec![],
        });
        for node in e.nodes.iter().chain(in_goals) {
            if registry.node(node).is_none() && registry.unavailable_node(node).is_none() {
                wrong.push(format!("{}: no node {node}", e.id));
            }
        }
        for p in &e.parameters {
            let known: Vec<_> = e.nodes.iter().filter_map(|n| registry.node(n)).collect();
            let has = |n: &&ov_core::RegisteredNode| n.definition.input(p.port.as_str()).is_some();
            if !known.is_empty() && !known.iter().any(has) {
                wrong.push(format!("{}: no input {}", e.id, p.port));
            }
        }
        for id in e.related.iter().map(String::as_str).chain(e.leads()) {
            let is = match id.strip_prefix("node:") {
                Some(n) => {
                    let n = NodeTypeId::new(n).unwrap();
                    registry.node(&n).is_some() || registry.unavailable_node(&n).is_some()
                }
                None => registry.learning_entry(id).is_some(),
            };
            if !is {
                wrong.push(format!("{}: nothing is {id}", e.id));
            }
        }
        for code in &e.codes {
            let written = [format!("\"{code}\""), format!("\"{code}: ")];
            if !written.iter().any(|w| source.contains(w)) {
                wrong.push(format!("{}: no code {code}", e.id));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn every_demonstration_runs_over_its_whole_range() {
    let registry = registry();
    let mut shown = 0;
    for (c, _) in registry.learning() {
        let Some(d) = &c.entry.demonstration else {
            continue;
        };
        let id = &c.entry.id;
        if let Some(why) = learn::about(&registry, id).unwrap().unavailable {
            // Only what this build cannot have may be missing, and it says so.
            assert!(
                c.entry.nodes.iter().any(|n| registry.node(n).is_none()),
                "{id}: {why}"
            );
            continue;
        }
        let mut seen = BTreeSet::new();
        for value in [d.from, d.start, (d.from + d.to) / 2.0, d.to] {
            let made = learn::demonstrate(&registry, id, value)
                .unwrap_or_else(|e| panic!("{id} at {value}: {e}"));
            assert_eq!(made.before.width(), made.after.width(), "{id}");
            // Some change only the picture, others only a number.
            seen.insert((format!("{:?}", made.values), made.after.data().to_vec()));
        }
        assert!(seen.len() > 1, "{id}: the value changes nothing");
        shown += 1;
    }
    assert!(shown >= 5);
}

#[test]
fn the_demonstrations_show_what_they_say() {
    let registry = registry();
    let of = |id: &str, value: f64, name: &str| -> f64 {
        let made = learn::demonstrate(&registry, id, value).unwrap();
        made.values[name].parse().unwrap()
    };
    let radius =
        |sweep| (of("openvision.demo.arc", sweep, "radius found (70 is true)") - 70.0).abs();
    assert!(radius(360.0) < 0.5, "all round: {}", radius(360.0));
    assert!(
        radius(15.0) > 5.0 * radius(360.0),
        "short arc: {}",
        radius(15.0)
    );
    let edges = |c| of("openvision.demo.contrast", c, "edges found");
    assert!(
        edges(0.5) > 10.0 && edges(20.0) == 1.0,
        "{} {}",
        edges(0.5),
        edges(20.0)
    );
    let found = |s| of("openvision.demo.smoothing", s, "edges found (4 are real)");
    assert!(
        found(0.0) > 4.0 && found(1.5) == 4.0 && found(10.0) < 4.0,
        "{} {} {}",
        found(0.0),
        found(1.5),
        found(10.0)
    );
    let brackets = |s| {
        of(
            "openvision.demo.score",
            s,
            "matches (3 brackets are visible)",
        )
    };
    assert!(
        brackets(0.5) == 3.0 && brackets(0.95) == 2.0,
        "{} {}",
        brackets(0.5),
        brackets(0.95)
    );
    let defects = |s| of("openvision.demo.background", s, "defects");
    assert_eq!(defects(149.0), 4.0);
    let regions = |a| of("openvision.demo.area", a, "regions");
    assert!(regions(0.0) > regions(20.0) && regions(20.0) > regions(400.0));
}

#[test]
fn every_example_opens_and_runs_as_it_is_copied() {
    let registry = Arc::new(registry());
    let folder = Folder::new("examples");
    let mut opened = 0;
    for (c, _) in registry.learning() {
        let Some(example) = &c.entry.example else {
            continue;
        };
        let at = folder.0.join(&c.entry.id);
        if example.open.is_none() {
            assert!(example.obtain.is_some());
            assert_eq!(
                learn::copy(&registry, &c.entry.id, &at).unwrap_err().code(),
                "nothing-to-copy"
            );
            continue;
        }
        let copied = learn::copy(&registry, &c.entry.id, &at).unwrap();
        assert_eq!(
            (copied.written.len(), copied.kept.len()),
            (c.files.len(), 0)
        );
        let mut session = Session::new(registry.clone());
        session.open(Path::new(&copied.open.unwrap())).unwrap();
        let run = session
            .run()
            .unwrap_or_else(|e| panic!("{}: {e}", c.entry.id));
        assert_eq!(run.report.status, RunStatus::Completed, "{}", c.entry.id);
        opened += 1;
    }
    assert!(opened >= 6);
}

/// A path leads somewhere, a comparison compares, and what a page names is
/// shown under its title. Notes on a node are part of the node's page.
#[test]
fn paths_comparisons_and_notes_lead_to_pages() {
    let registry = registry();
    let count = |kind| {
        let of = registry.learning().filter(|(c, _)| c.entry.kind == kind);
        of.count()
    };
    assert!(count(LearningKind::Path) >= 7 && count(LearningKind::Comparison) >= 7);
    let path = learn::about(&registry, "openvision.path.measure").unwrap();
    let steps = path.entry.as_ref().unwrap().path.as_ref().unwrap();
    for step in &steps.steps {
        assert!(path.leads.contains_key(&step.entry), "{}", step.entry);
    }
    let note = learn::about(&registry, "openvision.node.surface").unwrap();
    assert_eq!(note.id, "node:std.inspect.surface");
    assert!(note.node.is_some() && !note.demonstrations.is_empty() && !note.paths.is_empty());
    // Every number of a figure was checked when it was registered.
    let figures = registry
        .learning()
        .filter(|(c, _)| c.entry.figure.is_some());
    assert!(figures.count() >= 25);
}

/// The tutorial, done with the commands the window sends: after every step
/// that step is reached, and the next is not yet.
#[test]
fn the_tutorial_can_be_done_as_it_says() {
    let registry = Arc::new(registry());
    let folder = Folder::new("tutorial");
    let id = "openvision.tutorial.first";
    let copied = learn::copy(&registry, id, &folder.0).unwrap();
    let mut session = Session::new(registry.clone());
    session
        .open(Path::new(copied.open.as_ref().unwrap()))
        .unwrap();
    let edit = |session: &mut Session, command: Value| {
        session
            .apply(serde_json::from_value::<EditCommand>(command).unwrap())
            .unwrap();
    };
    let add =
        |ty: &str, id: &str| json!({"op": "add_node", "node_type": ty, "id": id, "position": null});
    let set = |n: &str, p: &str, v: Value| json!({"op": "set_binding", "node": n, "port": p, "binding": {"const": v}});
    let link = |a: &str, p: &str, b: &str, q: &str| json!({"op": "connect", "from_node": a, "from_port": p, "to_node": b, "to_port": q});
    let corner = |x: f64, y: f64| json!({"x": x, "y": y});
    let region = json!({"contours": [{"vertices": [corner(35.0, 40.0), corner(165.0, 40.0), corner(165.0, 200.0), corner(35.0, 200.0)]}]});
    let steps: Vec<(Vec<Value>, Option<&str>)> = vec![
        (vec![add("std.image.load", "load")], None),
        (vec![set("load", "path", json!("clean.pgm"))], None),
        (vec![], Some("std.image.load")),
        (
            vec![
                add("std.image.to_grayscale", "gray"),
                link("load", "image", "gray", "image"),
            ],
            None,
        ),
        (
            vec![
                add("std.image.threshold", "dark"),
                link("gray", "image", "dark", "image"),
                set("dark", "threshold", json!(110)),
                set("dark", "mode", json!("binary_inverse")),
            ],
            None,
        ),
        (
            vec![
                add("std.roi.statistics", "count"),
                link("dark", "image", "count", "image"),
                set("count", "roi", region),
            ],
            None,
        ),
        (
            vec![
                add("std.math.less_or_equal", "few"),
                link("count", "nonzero", "few", "a"),
                set("few", "b", json!(20.0)),
            ],
            None,
        ),
        (
            vec![
                json!({"op": "set_workflow_output", "id": "clean", "output": {"type": "core.bool", "source": {"node": "few", "port": "result"}}}),
            ],
            Some("std.math.less_or_equal"),
        ),
        (vec![set("load", "path", json!("dirty.pgm"))], None),
        (vec![], None),
    ];
    let last = steps.len() - 1;
    let count = registry
        .learning_entry(id)
        .unwrap()
        .0
        .entry
        .tutorial
        .as_ref()
        .unwrap()
        .steps
        .len();
    assert_eq!(count, steps.len());
    for (i, (commands, shown)) in steps.into_iter().enumerate() {
        let shown = shown.map(|s| NodeTypeId::new(s).unwrap());
        if i != last {
            let before = session.steps_reached(id, shown.as_ref()).unwrap();
            assert!(!before[i], "step {} is done before it begins", i + 1);
        }
        for command in commands {
            edit(&mut session, command);
        }
        if i == last {
            session.save(None).unwrap();
        } else if i >= 2 && session.diagnostics().iter().all(|d| !d.is_error()) {
            session.run().unwrap();
        }
        let reached = session.steps_reached(id, shown.as_ref()).unwrap();
        assert!(reached[i], "step {}: {:?}", i + 1, session.diagnostics());
    }
    // A second copy leaves the work alone.
    let again = learn::copy(&registry, id, &folder.0).unwrap();
    assert_eq!(again.kept, ["first_inspection.ovflow.json"]);
    assert!(again.written.is_empty());
}

#[test]
fn what_people_look_for_is_found() {
    let registry = registry();
    let first = |text: &str| {
        let page = learn::find(&registry, text, None);
        let ids: Vec<_> = page.found.into_iter().map(|f| f.id).take(4).collect();
        ids
    };
    for (text, wanted) in [
        ("roi", "openvision.concept.roi"),
        ("false alarm", "openvision.concept.false-rejection"),
        ("grr", "openvision.concept.gauge"),
        ("roi-outside-image", "openvision.problem.roi-outside"),
        ("find circle", "node:std.find.circle"),
        ("barcode", "openvision.example.industrial"),
        ("Minimum Contrast", "node:std.caliper.find_edges"),
        ("first inspection", "openvision.tutorial.first"),
    ] {
        assert!(
            first(text).iter().any(|id| id == wanted),
            "{text}: {:?}",
            first(text)
        );
    }
    assert_eq!(learn::find(&registry, "qqqq", None).total, 0);
    let examples = learn::find(&registry, "", Some(LearningKind::Example));
    assert!(examples.total >= 9);
}

#[test]
fn every_page_leads_to_each_other_thing_once_and_not_to_itself() {
    let registry = registry();
    let entries = registry.learning().map(|(c, _)| c.entry.id.clone());
    let nodes = registry
        .nodes()
        .map(|n| format!("node:{}", n.definition.id));
    for id in entries.chain(nodes).collect::<Vec<_>>() {
        let view = learn::about(&registry, &id).unwrap();
        for list in [&view.related, &view.used_in] {
            let ids: BTreeSet<_> = list.iter().map(|f| &f.id).collect();
            assert_eq!(ids.len(), list.len(), "{id}: {ids:?}");
            assert!(!ids.contains(&id), "{id}");
        }
    }
}

#[test]
fn a_node_is_explained_by_its_definition_and_what_extensions_add() {
    let registry = registry();
    let view = learn::about(&registry, "node:std.image.threshold").unwrap();
    let node = view.node.unwrap();
    assert_eq!(node.definition.display_name, "Threshold");
    assert!(
        node.parameters
            .iter()
            .any(|p| p.port.as_str() == "threshold" && !p.more.is_empty())
    );
    let used: Vec<_> = view.used_in.iter().map(|f| f.id.as_str()).collect();
    assert!(used.contains(&"openvision.tutorial.first"), "{used:?}");
    // Codes of its description lead to what explains them.
    let caliper = learn::about(&registry, "node:std.caliper.find_edges")
        .unwrap()
        .node
        .unwrap();
    let outside = caliper
        .codes
        .iter()
        .find(|(c, _)| c == "roi-outside-image")
        .unwrap();
    assert_eq!(
        outside.1.as_ref().unwrap().id,
        "openvision.problem.roi-outside"
    );
    let by_code = learn::about(&registry, "code:image-not-found").unwrap();
    assert_eq!(by_code.entry.unwrap().id, "openvision.problem.image");
    assert_eq!(
        learn::about(&registry, "code:what").unwrap_err().code(),
        "unknown-learning-entry"
    );
}

struct Other(fn() -> LearningContribution);
impl Extension for Other {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("other.notes"),
            name: "Other".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Notes.".into(),
        }
    }
    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.register_learning((self.0)());
        Ok(())
    }
}

fn entry(id: &str) -> LearningEntry {
    let text = json!({"id": id, "kind": "node", "title": "T", "summary": "S", "nodes": ["std.image.threshold"]});
    serde_json::from_value(text).unwrap()
}

#[test]
fn an_extension_adds_to_what_another_one_explains_and_cannot_leave_its_folder() {
    let mut r = registry();
    r.load(&Other(|| {
        let note = json!({"port": "threshold", "controls": "Our light."});
        let mut e = entry("other.threshold");
        e.parameters = vec![serde_json::from_value::<ParameterNote>(note).unwrap()];
        LearningContribution::new(e)
    }))
    .unwrap();
    let node = learn::about(&r, "node:std.image.threshold")
        .unwrap()
        .node
        .unwrap();
    assert!(node.parameters.iter().any(|p| p.controls == "Our light."));

    let refused = |make: fn() -> LearningContribution| {
        let e = registry().load(&Other(make)).unwrap_err();
        assert!(matches!(e, RegistryError::InvalidLearning { .. }), "{e}");
        e.to_string()
    };
    assert!(refused(|| LearningContribution::new(entry("openvision.mine"))).contains("other."));
    assert!(
        refused(|| LearningContribution::new(entry("other.x")).with_file("../x", vec![1]))
            .contains("below")
    );
    assert!(
        refused(|| LearningContribution::new(entry("other.x")).with_file("C:/x", vec![1]))
            .contains("below")
    );
    let nothing = refused(|| {
        let mut e = entry("other.x");
        let steps = vec![TutorialStep {
            title: "a".into(),
            text: "b".into(),
            how: String::new(),
            goals: vec![],
        }];
        e.tutorial = Some(Tutorial {
            objective: "o".into(),
            needs: vec![],
            minutes: 1,
            open: "a".into(),
            steps,
        });
        LearningContribution::new(e).with_file("a", vec![1])
    });
    assert!(nothing.contains("when it is done"), "{nothing}");
}
