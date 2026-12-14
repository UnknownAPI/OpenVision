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
