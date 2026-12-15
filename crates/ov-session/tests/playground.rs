//! Expressions typed against the values of the last run: typed results and
//! typed problems, without running anything or changing the document.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use ov_core::{Scalar, Type, ValueSummary, core_types};

#[test]
fn an_expression_is_typed_and_computed_over_the_last_run() {
    let mut project = Project::new("playground");
    let none = project.session.evaluate_expression("$count.count");
    assert_eq!(none.problem.unwrap().code, "no-run");
    assert!(none.value.is_none() && none.revision.is_none());

    project.session.run().unwrap();
    let revision = project.session.revision();
    let before = project.session.state();
    let ran = project.ran();

    let answer = project
        .session
        .evaluate_expression(" $count.count * 2 + @level ");
    assert_eq!(answer.expression, "$count.count * 2 + @level");
    assert_eq!(answer.revision, Some(revision));
    assert_eq!(answer.ty, Some(Type::from(core_types::INT)), "{answer:?}");
    assert!(answer.problem.is_none(), "{:?}", answer.problem);
    match answer.value {
        Some(ValueSummary::Scalar(Scalar::Int(value))) => assert_eq!(value, 38 * 48 * 2 + 100),
        other => panic!("{other:?}"),
    }
    let float = project.session.evaluate_expression("$count.count / 2.0");
    assert_eq!(float.ty, Some(Type::from(core_types::FLOAT)));

    // Problems have the codes of the language, and a place in the text.
    let syntax = project.session.evaluate_expression("$count.count +");
    let problem = syntax.problem.unwrap();
    assert_eq!(problem.code, "expression-syntax");
    assert!(problem.start.is_some());
    let typed = project
        .session
        .evaluate_expression("$count.count + \"text\"");
    assert_eq!(typed.problem.unwrap().code, "type-mismatch");
    let unknown = project.session.evaluate_expression("$nowhere.count");
    assert!(unknown.problem.is_some() && unknown.value.is_none());
    let divided = project.session.evaluate_expression("$count.count / 0");
    assert!(divided.ty.is_some(), "typed although it cannot be computed");
    assert_eq!(divided.problem.unwrap().code, "expression-evaluation");

    // Nothing ran and nothing changed.
    assert_eq!(project.ran(), 0);
    assert_eq!(ran, 1);
    assert_eq!(project.session.state(), before);
}
