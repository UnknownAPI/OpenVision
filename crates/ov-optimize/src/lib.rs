//! The headless optimization service (ADR 0077).
//!
//! An [`Optimization`] varies settings of a workflow within a typed space,
//! evaluates every combination with `ov-eval` on samples that may be
//! developed with, and keeps each trial with its evidence, failed ones too.
//! It changes no workflow: what comes of it are candidates, a person's or an
//! agent's recorded choice, and a patch. Samples of a locked partition are
//! refused; a chosen trial is evaluated on them separately.
//!
//! What to try next is said by a [`ov_core::search::SearchStrategy`]; those
//! here are registered like an extension's.

mod analysis;
mod definition;
mod optimization;
pub mod pareto;
pub mod service;
mod space;
mod strategies;

pub use analysis::{Analysis, Association, Best, Candidate};
pub use definition::{
    Achieved, Aim, Definition, MOST_TRIALS, Objective, Over, Place, Requirement, Search,
    SearchParameter, TrialBudget, Values,
};
pub use optimization::{
    Ended, Extension, FinalEvaluation, OPTIMIZATIONS, Optimization, OptimizationStatus, Reason,
    Record, Selection, State, Trial, TrialStatus,
};
pub use space::{Broken, Setting, Space};
pub use strategies::OptimizeExtension;
