//! Repeatable headless benchmarking of a compiled workflow.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ov_core::{InterfaceId, NodeId, NodeTypeId, Value};
use serde::Serialize;

use crate::execute::{ExecutionReport, Executor, RunOptions, RunStatus, nanos};

#[derive(Clone, Copy, Debug)]
pub struct BenchOptions {
    /// Runs executed and discarded before measuring.
    pub warmup: u32,
    /// Measured runs. Must be at least 1.
    pub iterations: u32,
}

/// Summary statistics over a set of duration samples, in nanoseconds.
/// Percentiles use the nearest-rank method.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "DurationStats"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stats {
    pub samples: usize,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub min_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub max_ns: u64,
    pub mean_ns: f64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub median_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub p95_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub p99_ns: u64,
}

impl Stats {
    /// Returns `None` for an empty sample set.
    pub fn from_samples(samples: &[Duration]) -> Option<Self> {
        let samples: Vec<u64> = samples.iter().copied().map(nanos).collect();
        Self::from_nanos(&samples)
    }

    /// The same of numbers of nanoseconds.
    pub fn from_nanos(samples: &[u64]) -> Option<Self> {
        let mut sorted = samples.to_vec();
        sorted.sort_unstable();
        let (first, last) = (*sorted.first()?, *sorted.last()?);
        let sum: f64 = sorted.iter().map(|v| *v as f64).sum();
        let rank = |percentile: f64| -> u64 {
            let position = (percentile / 100.0 * sorted.len() as f64).ceil() as usize;
            sorted[position.clamp(1, sorted.len()) - 1]
        };
        Some(Self {
            samples: sorted.len(),
            min_ns: first,
            max_ns: last,
            mean_ns: sum / sorted.len() as f64,
            median_ns: rank(50.0),
            p95_ns: rank(95.0),
            p99_ns: rank(99.0),
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct NodeBench {
    pub node: NodeId,
    pub node_type: NodeTypeId,
    pub stats: Stats,
}

#[derive(Clone, Debug, Serialize)]
pub struct BenchReport {
    pub warmup: u32,
    pub iterations: u32,
    /// Wall time of a complete run.
    pub total: Stats,
    /// The wall time of every measured run, in the order they ran.
    pub samples_ns: Vec<u64>,
    /// Engine overhead per run: total minus time spent inside nodes.
    pub overhead: Stats,
    /// Per-node execution time, in execution order.
    pub nodes: Vec<NodeBench>,
}

#[derive(Debug, thiserror::Error)]
pub enum BenchError {
    #[error("at least one measured iteration is required")]
    NoIterations,
    #[error("run {run} did not complete (status {:?}); refusing to benchmark a failing workflow", .report.status)]
    RunFailed {
        /// Zero-based index counting warm-up runs.
        run: u32,
        report: Box<ExecutionReport>,
    },
}

/// Runs the workflow `warmup + iterations` times and summarises the timings
/// of the measured runs. Every run must complete successfully.
pub fn run_benchmark(
    executor: &mut Executor,
    inputs: &BTreeMap<InterfaceId, Value>,
    run_options: &RunOptions,
    options: BenchOptions,
) -> Result<BenchReport, BenchError> {
    if options.iterations == 0 {
        return Err(BenchError::NoIterations);
    }
    let mut totals = Vec::with_capacity(options.iterations as usize);
    let mut overheads = Vec::with_capacity(options.iterations as usize);
    let mut per_node: Vec<(NodeId, NodeTypeId, Vec<Duration>)> = Vec::new();

    for run in 0..options.warmup + options.iterations {
        let report = executor.run(inputs, run_options);
        if report.status != RunStatus::Completed {
            return Err(BenchError::RunFailed {
                run,
                report: Box::new(report),
            });
        }
        if run < options.warmup {
            continue;
        }
        totals.push(report.total_duration);
        overheads.push(report.total_duration.saturating_sub(report.busy_duration()));
        if per_node.is_empty() {
            per_node = report
                .nodes
                .iter()
                .map(|n| (n.node.clone(), n.node_type.clone(), Vec::new()))
                .collect();
        }
        for (entry, node) in per_node.iter_mut().zip(&report.nodes) {
            entry.2.push(node.duration);
        }
    }

    let total = Stats::from_samples(&totals).ok_or(BenchError::NoIterations)?;
    let overhead = Stats::from_samples(&overheads).ok_or(BenchError::NoIterations)?;
    let nodes = per_node
        .into_iter()
        .filter_map(|(node, node_type, samples)| {
            Stats::from_samples(&samples).map(|stats| NodeBench {
                node,
                node_type,
                stats,
            })
        })
        .collect();
    Ok(BenchReport {
        warmup: options.warmup,
        iterations: options.iterations,
        total,
        samples_ns: totals.iter().copied().map(nanos).collect(),
        overhead,
        nodes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statistics_use_nearest_rank_percentiles() {
        let samples: Vec<Duration> = (1..=100).map(Duration::from_nanos).collect();
        let stats = Stats::from_samples(&samples).unwrap();
        assert_eq!(stats.samples, 100);
        assert_eq!((stats.min_ns, stats.max_ns), (1, 100));
        assert_eq!(stats.median_ns, 50);
        assert_eq!(stats.p95_ns, 95);
        assert_eq!(stats.p99_ns, 99);
        assert!((stats.mean_ns - 50.5).abs() < 1e-9);
    }

    #[test]
    fn statistics_handle_single_and_empty_sets() {
        assert!(Stats::from_samples(&[]).is_none());
        let stats = Stats::from_samples(&[Duration::from_nanos(7)]).unwrap();
        assert_eq!((stats.min_ns, stats.median_ns, stats.p99_ns), (7, 7, 7));
    }
}

/// One-time costs paid before the first run: reading the document,
/// validating and planning it, and creating the node objects.
#[derive(Clone, Debug, Serialize)]
pub struct PreparationBench {
    pub iterations: u32,
    /// `Workflow::from_json`.
    pub parse: Stats,
    /// `compile`: validation, type resolution and plan construction.
    pub compile: Stats,
    /// `Executor::new`: one node object per step.
    pub instantiate: Stats,
}

/// Measures the preparation phases of `text` repeatedly. Returns `None` when
/// the document does not parse or compile, or `iterations` is zero.
pub fn benchmark_preparation(
    text: &str,
    registry: &ov_core::Registry,
    iterations: u32,
) -> Option<PreparationBench> {
    let mut parse = Vec::with_capacity(iterations as usize);
    let mut compile = Vec::with_capacity(iterations as usize);
    let mut instantiate = Vec::with_capacity(iterations as usize);
    for _ in 0..iterations {
        let started = Instant::now();
        let workflow = crate::workflow::Workflow::from_json(text).ok()?;
        parse.push(started.elapsed());
        let started = Instant::now();
        let result = crate::compile::compile(&workflow, registry);
        compile.push(started.elapsed());
        let plan = result.plan?;
        let started = Instant::now();
        let executor = Executor::new(plan).ok()?;
        instantiate.push(started.elapsed());
        drop(executor);
    }
    Some(PreparationBench {
        iterations,
        parse: Stats::from_samples(&parse)?,
        compile: Stats::from_samples(&compile)?,
        instantiate: Stats::from_samples(&instantiate)?,
    })
}
