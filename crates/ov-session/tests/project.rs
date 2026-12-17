//! Comparing workflows by what they mean, what a change may reach, and the
//! index of a project's files.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;

use common::*;
use ov_session::{
    Category, ChangeKind, ChangedPart, Layout, NodeLayout, ProjectIndex, ProjectQuery,
    compare_workflows, impact,
};
use serde_json::json;

#[test]
fn moving_a_node_is_no_change_of_the_workflow() {
    let mut project = Project::new("compare");
    let registry = project.registry();
    let before = document();
    let (here, mut there) = (Layout::default(), Layout::default());
    let place = NodeLayout {
        x: 40,
        y: 7,
        collapsed: false,
    };
    there.nodes.insert(node("load"), place);
    let moved = compare_workflows(&before, &before, Some((&here, &there)), &registry);
    assert!(moved.layout_only() && moved.same_meaning);

    project
        .session
        .apply(set("threshold", "threshold", json!(9)))
        .unwrap();
    project
        .session
        .apply(set("load", "path", json!("other.ppm")))
        .unwrap();
    let after = project.session.workflow();
    let comparison = compare_workflows(&before, after, Some((&here, &there)), &registry);
    assert!(!comparison.same_meaning && !comparison.layout_only());
    let said: Vec<_> = (comparison.changes.iter())
        .map(|c| (c.id.as_str(), c.part, c.kind))
        .collect();
    assert_eq!(
        said,
        [
            ("load", ChangedPart::Parameter, ChangeKind::Changed),
            ("threshold", ChangedPart::Connection, ChangeKind::Changed),
        ]
    );
}

/// Edits of every kind; each is said once and can be taken back by itself.
#[test]
fn every_change_of_the_document_is_said_and_taken_back() {
    let mut project = Project::new("changes");
    let file = project.folder.join("part.ovflow.json");
    let session = &mut project.session;
    session.save(Some(&file)).unwrap();
    let unchanged = session.changes(None).unwrap();
    assert!(unchanged.same_meaning && !unchanged.layout_differs && unchanged.changes.is_empty());

    let command = |c: serde_json::Value| serde_json::from_value(c).unwrap();
    let commands: Vec<ov_session::EditCommand> = vec![
        set("threshold", "threshold", json!(9)),
        command(json!({"op": "set_metadata", "name": "Other", "description": "x"})),
        command(json!({"op": "remove_nodes", "nodes": ["window", "count"]})),
        command(
            json!({"op": "add_node", "node_type": "example.image.invert", "id": "more", "position": null}),
        ),
        command(json!({"op": "set_order", "node": "more", "after": ["load"]})),
        command(
            json!({"op": "set_variable", "id": "limit", "variable": {"scope": "constant", "type": "core.int", "source": {"const": 3}}}),
        ),
        command(json!({"op": "set_subgraph", "id": "spare", "name": "", "description": ""})),
        command(
            json!({"op": "within", "subgraph": "halve", "command": {"op": "set_binding", "node": "divide", "port": "b", "binding": {"const": 4.0}}}),
        ),
    ];
    for c in commands {
        session.apply(c).unwrap();
    }
    let edited = session.workflow().clone();
    let said = session.changes(None).unwrap();
    assert_eq!(said.revision, session.revision());
    assert_eq!(said.with.as_deref(), Some(&*file.display().to_string()));
    assert_eq!(said.changes.len(), 10, "{:?}", said.changes);
    assert!(said.impact.nodes.contains(&"threshold".to_owned()));
    // Asking changed nothing.
    assert_eq!(session.workflow(), &edited);

    while let Some(change) = session.changes(None).unwrap().changes.into_iter().next() {
        let left = session.changes(None).unwrap().changes.len();
        session.apply(change.restore.unwrap()).unwrap();
        assert_eq!(
            session.changes(None).unwrap().changes.len(),
            left - 1,
            "{:?}",
            change.change
        );
    }
    assert!(session.changes(None).unwrap().same_meaning);
    assert!(!session.is_dirty());

    // Another file, also one this one was made from.
    session.undo().unwrap();
    let other = project.folder.join("other.ovflow.json");
    std::fs::copy(&file, &other).unwrap();
    let compared = session.changes(Some(&other)).unwrap();
    assert_eq!(compared.changes.len(), 1);
    assert!(session.changes(Some(&project.folder.join("none"))).is_err());
}

/// What a canvas draws of two versions over each other: removed nodes where
/// they stood, and every connection and node that differs, graph by graph.
#[test]
fn the_graphs_of_two_versions_are_compared_for_the_canvas() {
    let mut project = Project::new("graphs");
    let file = project.folder.join("part.ovflow.json");
    let session = &mut project.session;
    let at = |x: f64, y: f64| ov_session::Position { x, y };
    session.update_layout(ov_session::LayoutUpdate::MoveNodes {
        positions: [(node("window"), at(300.0, 180.0))].into_iter().collect(),
    });
    session.save(Some(&file)).unwrap();
    assert!(session.changes(None).unwrap().graphs.is_empty());

    let command = |c: serde_json::Value| serde_json::from_value(c).unwrap();
    for c in [
        command(json!({"op": "remove_nodes", "nodes": ["window"]})),
        command(
            json!({"op": "set_binding", "node": "threshold", "port": "image", "binding": {"connection": {"node": "gray", "port": "image"}}}),
        ),
        command(
            json!({"op": "add_node", "node_type": "example.image.invert", "id": "more", "position": null}),
        ),
        command(
            json!({"op": "within", "subgraph": "halve", "command": {"op": "set_binding", "node": "divide", "port": "b", "binding": {"const": 4.0}}}),
        ),
    ] {
        session.apply(c).unwrap();
    }
    let graphs = session.changes(None).unwrap().graphs;
    assert_eq!(graphs.len(), 2, "{graphs:?}");
    let own = &graphs[0];
    assert_eq!(own.function, None);
    assert_eq!(own.added_nodes, [node("more")]);
    assert_eq!(own.changed_nodes, [node("threshold")]);
    let removed = &own.removed_nodes;
    assert_eq!(removed.len(), 1);
    assert_eq!(
        (removed[0].id.as_str(), removed[0].x, removed[0].y),
        ("window", 300, 180)
    );
    assert!(!removed[0].title.is_empty());
    let wire = |from: &str, to: &str| ov_session::ComparedConnection {
        from_node: node(from),
        from_port: port("image"),
        to_node: node(to),
        to_port: port("image"),
    };
    assert_eq!(
        own.removed_connections,
        [wire("model", "threshold"), wire("model", "window")]
    );
    assert_eq!(own.added_connections, [wire("gray", "threshold")]);
    let inner = &graphs[1];
    assert_eq!(inner.function, Some(function("halve")));
    assert_eq!(inner.changed_nodes, [node("divide")]);
    assert!(inner.removed_nodes.is_empty() && inner.removed_connections.is_empty());

    // Compared with another file, the same: it is the earlier version.
    let other = project.folder.join("other.ovflow.json");
    std::fs::copy(&file, &other).unwrap();
    std::fs::copy(
        project.folder.join("part.ovflow.layout.json"),
        project.folder.join("other.ovflow.layout.json"),
    )
    .unwrap();
    assert_eq!(
        project.session.changes(Some(&other)).unwrap().graphs,
        graphs
    );
}

#[test]
fn what_a_change_may_reach_is_followed_through_the_workflow() {
    let mut project = Project::new("impact");
    let before = document();
    let registry = project.registry();
    project
        .session
        .apply(set("threshold", "threshold", json!(9)))
        .unwrap();
    let reached = impact(&before, project.session.workflow(), &registry);
    assert_eq!(reached.nodes, ["count", "half", "threshold"]);
    assert_eq!(reached.outputs, [interface("bright"), interface("half")]);
    // Inside a function, seen from where it is called.
    let mut inner = before.clone();
    let nodes = &mut inner.subgraphs.get_mut(&function("halve")).unwrap().nodes;
    let divide = nodes.get_mut(&node("divide")).unwrap();
    divide.inputs.insert(
        port("b"),
        serde_json::from_value(json!({"const": 4.0})).unwrap(),
    );
    let reached = impact(&before, &inner, &registry);
    assert_eq!(reached.functions, [function("halve")]);
    assert_eq!(reached.outputs, [interface("half")]);
}

#[test]
fn a_project_is_read_again_only_where_it_changed() {
    let project = Project::new("index");
    let registry = project.registry();
    let mut index = ProjectIndex::open(&project.folder, &registry).unwrap();
    let workflow = index.entry("bright.ovflow.json").expect("found");
    assert_eq!(workflow.category, Category::Workflow);
    let users = index.used_by("picture.ppm");
    assert_eq!(users.len(), 1, "{users:?}");
    assert_eq!(users[0].0, "bright.ovflow.json");

    let nothing = index.refresh(&registry);
    assert_eq!((nothing.read, nothing.removed), (0, 0));
    std::fs::remove_file(project.folder.join("picture.ppm")).unwrap();
    let gone = index.refresh(&registry);
    assert_eq!(gone.removed, 1);
    let broken = index.find(&ProjectQuery {
        problems: true,
        ..ProjectQuery::default()
    });
    assert_eq!(broken.entries.len(), 1, "the workflow misses its picture");
}

#[test]
fn the_examples_are_a_project() {
    let project = Project::new("index-examples");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/foreground-ratio");
    let index = ProjectIndex::open(&root, &project.registry()).unwrap();
    let suite = index.entry("foreground_ratio.ovtest.json").unwrap();
    assert_eq!(suite.category, Category::Test);
    let users: Vec<_> = (index.used_by("foreground_ratio.ovflow.json").into_iter())
        .map(|(path, _)| path)
        .collect();
    assert!(
        users.contains(&"foreground_ratio.ovtest.json".to_owned()),
        "{users:?}"
    );
    assert!(!index.may_concern("sample.ppm").is_empty());
}

/// A workflow and its layout, a test and a study name a picture; a model is
/// named by a manifest whose content is pinned.
#[test]
fn a_file_is_renamed_with_everything_that_names_it() {
    let project = Project::new("rename");
    let folder = &project.folder;
    let write = |name: &str, text: &str| {
        std::fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
        std::fs::write(folder.join(name), text).unwrap();
    };
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    write(
        "bright.ovflow.layout.json",
        r#"{"format": "openvision.layout", "format_version": 1, "run_inputs": {"p": "picture.ppm"}}"#,
    );
    write(
        "tests/bright.ovtest.json",
        r#"{"format": "openvision.test", "workflow": "../bright.ovflow.json",   "image": "../picture.ppm"}"#,
    );
    write(
        "old.ovstudy.json",
        r#"{"format": "openvision.study", "file": "picture.ppm"}"#,
    );
    let registry = project.registry();
    let open = || ProjectIndex::open(folder, &registry).unwrap();
    let codes = |plan: &ov_session::RenamePlan| -> Vec<String> {
        plan.refused.iter().map(|p| p.code.clone()).collect()
    };

    let index = open();
    let before = read("bright.ovflow.json");
    let plan = index.plan_rename("picture.ppm", "images/part.ppm").unwrap();
    assert!(plan.refused.is_empty() && !plan.done, "{plan:?}");
    assert_eq!(read("bright.ovflow.json"), before);
    let changes: Vec<_> = (plan.changes.iter())
        .map(|c| (c.path.as_str(), c.places))
        .collect();
    assert_eq!(
        changes,
        [("bright.ovflow.json", 2), ("tests/bright.ovtest.json", 1)]
    );

    assert!(index.rename("picture.ppm", "images/part.ppm").unwrap().done);
    assert_eq!(
        read("bright.ovflow.json"),
        before.replace("picture.ppm", "images/part.ppm")
    );
    assert!(read("bright.ovflow.layout.json").contains(r#""p": "images/part.ppm""#));
    assert!(read("tests/bright.ovtest.json").contains(r#",   "image": "../images/part.ppm""#));
    assert!(read("old.ovstudy.json").contains("\"picture.ppm\""));
    assert!(!folder.join("picture.ppm").exists());

    // A workflow that goes elsewhere takes its layout along and still finds
    // its picture; the test finds the workflow.
    let index = open();
    let done = index
        .rename("bright.ovflow.json", "flows/bright.ovflow.json")
        .unwrap();
    assert!(done.done, "{done:?}");
    assert!(read("flows/bright.ovflow.json").contains("../images/part.ppm"));
    assert!(read("flows/bright.ovflow.layout.json").contains("../images/part.ppm"));
    assert!(read("tests/bright.ovtest.json").contains("../flows/bright.ovflow.json"));
    let index = open();
    for entry in index.entries().filter(|e| e.category != Category::Evidence) {
        assert!(entry.references.iter().all(|r| !r.missing), "{entry:?}");
    }

    // All of it goes along with the folder, until something is named by its
    // full path.
    let outside = |index: &ProjectIndex| -> Vec<String> {
        let tied = index
            .entries()
            .filter(|e| e.references.iter().any(|r| r.outside));
        tied.map(|e| e.path.clone()).collect()
    };
    assert_eq!(outside(&index), [""; 0]);
    let text = read("flows/bright.ovflow.json");
    let full = folder
        .join("images/part.ppm")
        .to_string_lossy()
        .replace('\\', "/");
    write(
        "tied.ovflow.json",
        &text.replace("../images/part.ppm", &full),
    );
    assert_eq!(outside(&open()), ["tied.ovflow.json"]);
    std::fs::remove_file(folder.join("tied.ovflow.json")).unwrap();

    let refused = |from: &str, to: &str| codes(&index.rename(from, to).unwrap());
    assert_eq!(refused("none.ppm", "other.ppm"), ["not-found"]);
    assert_eq!(
        refused("images/part.ppm", "images/part.png"),
        ["other-ending"]
    );
    assert_eq!(refused("images/part.ppm", "../part.ppm"), ["invalid-name"]);
    assert_eq!(
        refused("flows/bright.ovflow.json", "flows/bright.ovflow.json"),
        ["same-name"]
    );
    write(
        "model.ovmodel.json",
        r#"{"format": "openvision.other", "file": "images/part.ppm"}"#,
    );
    let plan = open().rename("images/part.ppm", "images/b.ppm").unwrap();
    assert_eq!(codes(&plan), ["pinned-content"]);
    assert!(folder.join("images/part.ppm").exists());
}
