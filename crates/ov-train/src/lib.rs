//! Training as a service without a window (M8.5; ADR 0070 to 0072): worker
//! processes, prepared data, experiments, exported models and their
//! approval, and the choice of samples worth a review.
//!
//! [`service`] holds every operation once; the command line, MCP and the
//! desktop pass requests to it.

pub mod active;
pub mod compare;
pub mod experiment;
pub mod journey;
pub mod models;
pub mod prepare;
pub mod remote;
mod report;
mod selectors;
pub mod service;
pub mod transfer;
pub mod worker;

pub use selectors::TrainExtension;
