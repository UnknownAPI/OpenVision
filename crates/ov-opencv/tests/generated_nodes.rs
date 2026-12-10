//! Behaviour tests of the generated nodes. The cases are generated with the
//! nodes (`generated_nodes/cases.rs`, see tools/codegen.rs); the helpers in
//! `support` are written by hand.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]
// Generated cases loop over the accepted formats, sometimes only one.
#![allow(clippy::single_element_loop)]

#[path = "generated_nodes/support/mod.rs"]
mod support;

#[rustfmt::skip]
#[path = "generated_nodes/cases.rs"]
mod cases;
