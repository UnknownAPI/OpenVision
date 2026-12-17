//! Benchmarks that are kept, and what comparing two of them can say
//! (ADR 0076).
//!
//! A record holds every measured time, not only their summary, with all that
//! has to be equal before two records may be compared: the plan, its inputs,
//! the machine, the build and how it was measured. [`compare_records`] says what is
//! not equal, and calls a difference a difference only if chance does not
//! explain it.

use std::time::{SystemTime, UNIX_EPOCH};

use ov_core::{Value, content_key};
use serde::{Deserialize, Serialize};

use crate::bench::{BenchReport, Stats};
use crate::compile::Plan;
use crate::execute::RunOptions;
use crate::profile::MemoryProfile;

/// The version of the format of a [`BenchmarkRecord`].
pub const RECORD_VERSION: u32 = 1;

/// The computer something was measured on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub os: String,
    pub architecture: String,
    /// As the system names it; absent if it does not.
    pub processor: Option<String>,
    pub logical_processors: usize,
}

impl Machine {
    /// The computer this runs on.
    pub fn here() -> Self {
        let processor = if cfg!(target_os = "linux") {
            std::fs::read_to_string("/proc/cpuinfo")
                .ok()
                .and_then(|text| {
                    let line = text.lines().find(|line| line.starts_with("model name"))?;
                    Some(line.split_once(':')?.1.trim().to_owned())
                })
        } else {
            std::env::var("PROCESSOR_IDENTIFIER").ok()
        };
        Self {
            os: std::env::consts::OS.to_owned(),
            architecture: std::env::consts::ARCH.to_owned(),
            processor,
            logical_processors: std::thread::available_parallelism().map_or(1, usize::from),
        }
    }
}

/// What ran: equal in two records that measured the same computation.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    /// The identity of the plan (ADR 0073).
    pub plan: String,
    /// The engine, the extensions and the backends with their versions.
    pub made_with: String,
    /// The identity of each input; `null` where it has none.
    pub inputs: std::collections::BTreeMap<String, Option<String>>,
}

/// How it was measured.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Method {
    pub warmup: u32,
    pub iterations: u32,
    /// The most threads a run could use.
    pub threads: usize,
    pub diagnostics: String,
    pub trace: String,
    /// Whether results of earlier runs could be used again.
    pub reuse: bool,
    /// Whether this build was made for speed. A debug build says nothing
    /// about how fast a release build is.
    pub optimized_build: bool,
}

/// A benchmark that can be kept.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkRecord {
    pub record_version: u32,
    /// What a person calls it: a commit, a change.
    pub label: String,
    /// The name of the workflow. Never its path.
    pub workflow: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub recorded_unix_ms: u64,
    pub measured: Measured,
    pub machine: Machine,
    pub method: Method,
    /// The time of every measured run, in the order they ran.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub total_ns: Vec<u64>,
    /// The medians of the nodes.
    pub nodes: Vec<RecordedNode>,
    /// What the values of one run hold; from a run that was not timed.
    pub memory: Option<MemoryProfile>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordedNode {
    pub node: String,
    pub node_type: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub median_ns: u64,
}

impl BenchmarkRecord {
    /// Keeps what [`crate::run_benchmark`] measured.
    pub fn new(
        label: &str,
        workflow: &str,
        plan: &Plan,
        inputs: &std::collections::BTreeMap<ov_core::InterfaceId, Value>,
        options: &RunOptions,
        report: &BenchReport,
        memory: Option<MemoryProfile>,
    ) -> Self {
        let key = |value: &Value| content_key(value).map(|key| key.to_string());
        let threads = match options.threads {
            0 => ov_core::threads::capacity(),
            threads => threads,
        };
        Self {
            record_version: RECORD_VERSION,
            label: label.to_owned(),
            workflow: workflow.to_owned(),
            recorded_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| {
                    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
                }),
            measured: Measured {
                plan: plan.identity().to_string(),
                made_with: plan.made_with.to_string(),
                inputs: (inputs.iter())
                    .map(|(id, value)| (id.to_string(), key(value)))
                    .collect(),
            },
            machine: Machine::here(),
            method: Method {
                warmup: report.warmup,
                iterations: report.iterations,
                threads,
                diagnostics: format!("{:?}", options.diagnostics).to_lowercase(),
                trace: format!("{:?}", options.trace.level).to_lowercase(),
                reuse: options.cache.is_some(),
                optimized_build: !cfg!(debug_assertions),
            },
            total_ns: report.samples_ns.clone(),
            nodes: (report.nodes.iter())
                .map(|node| RecordedNode {
                    node: node.node.to_string(),
                    node_type: node.node_type.to_string(),
                    median_ns: node.stats.median_ns,
                })
                .collect(),
            memory,
        }
    }

    /// Reads a record.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let record: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if record.record_version != RECORD_VERSION {
            return Err(format!(
                "a record of version {}; this program reads version {RECORD_VERSION}",
                record.record_version
            ));
        }
        if record.total_ns.is_empty() {
            return Err("the record holds no measurement".to_owned());
        }
        Ok(record)
    }
}

/// What differs between two records beside what was to be compared.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Incomparable {
    /// `plan`, `inputs`, `machine`, `build`, `method`.
    pub what: String,
    pub before: String,
    pub after: String,
    /// What it means for the comparison.
    pub meaning: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Faster,
    Slower,
    /// Chance explains what was seen, or it is too small to matter.
    NoDifferenceShown,
    /// Too few measurements for chance ever to be excluded.
    TooFewMeasurements,
}

/// Two benchmarks side by side.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecordComparison {
    pub before: Stats,
    pub after: Stats,
    /// Median after divided by median before.
    pub ratio: f64,
    /// How likely chance alone gives two samples at least this different
    /// (Mann–Whitney, two-sided, normal approximation).
    pub p: f64,
    pub verdict: Verdict,
    /// What makes the two not directly comparable; empty when nothing does.
    pub warnings: Vec<Incomparable>,
}

/// A difference has to be less likely than this by chance.
const LEVEL: f64 = 0.01;

/// A smaller change of the median is not called one: runs in one process
/// share what chance did to that process (where its memory lies, what else
/// the machine was doing), which no test on them can see.
const SMALLEST: f64 = 0.03;

/// Compares two records.
pub fn compare_records(
    before: &BenchmarkRecord,
    after: &BenchmarkRecord,
) -> Option<RecordComparison> {
    let mut warnings = Vec::new();
    let mut note = |what: &str, old: String, new: String, meaning: &str| {
        if old != new {
            warnings.push(Incomparable {
                what: what.to_owned(),
                before: old,
                after: new,
                meaning: meaning.to_owned(),
            });
        }
    };
    let (a, b) = (before, after);
    note(
        "plan",
        a.measured.plan.clone(),
        b.measured.plan.clone(),
        "the two compute something else, or with other versions: a difference is not one of speed \
         alone",
    );
    note(
        "inputs",
        format!("{:?}", a.measured.inputs),
        format!("{:?}", b.measured.inputs),
        "the work depends on the inputs",
    );
    note(
        "machine",
        format!("{:?}", a.machine),
        format!("{:?}", b.machine),
        "a difference may be the machine's",
    );
    let build = |record: &BenchmarkRecord| {
        if record.method.optimized_build {
            "release"
        } else {
            "debug"
        }
    };
    note(
        "build",
        build(a).to_owned(),
        build(b).to_owned(),
        "a debug build compared with a release build says nothing about a change",
    );
    let method = |record: &BenchmarkRecord| {
        let m = &record.method;
        format!(
            "{} threads, diagnostics {}, trace {}, reuse {}",
            m.threads, m.diagnostics, m.trace, m.reuse
        )
    };
    note(
        "method",
        method(a),
        method(b),
        "measured in another way, which may be what is to be compared",
    );
    let stats = |record: &BenchmarkRecord| Stats::from_nanos(&record.total_ns);
    let (old, new) = (stats(a)?, stats(b)?);
    let ratio = new.median_ns as f64 / (old.median_ns as f64).max(1.0);
    let p = mann_whitney(&a.total_ns, &b.total_ns);
    let verdict = if least_p(a.total_ns.len(), b.total_ns.len()) >= LEVEL {
        Verdict::TooFewMeasurements
    } else if p >= LEVEL || (ratio - 1.0).abs() < SMALLEST {
        Verdict::NoDifferenceShown
    } else if ratio < 1.0 {
        Verdict::Faster
    } else {
        Verdict::Slower
    };
    Some(RecordComparison {
        before: old,
        after: new,
        ratio,
        p,
        verdict,
        warnings,
    })
}

/// The p value of two samples that do not overlap at all.
fn least_p(n: usize, m: usize) -> f64 {
    let low: Vec<u64> = (0..n as u64).collect();
    let high: Vec<u64> = (n as u64..(n + m) as u64).collect();
    mann_whitney(&low, &high)
}

/// The two-sided p value of the Mann–Whitney U test with the normal
/// approximation, corrected for ties and continuity.
fn mann_whitney(a: &[u64], b: &[u64]) -> f64 {
    let mut all: Vec<(u64, bool)> = (a.iter().map(|v| (*v, true)))
        .chain(b.iter().map(|v| (*v, false)))
        .collect();
    all.sort_unstable();
    let (n, m, total) = (a.len() as f64, b.len() as f64, all.len() as f64);
    if a.is_empty() || b.is_empty() || total < 3.0 {
        return 1.0;
    }
    let (mut ranks, mut ties) = (0.0, 0.0);
    let mut at = 0;
    while at < all.len() {
        let same = all[at..].iter().take_while(|v| v.0 == all[at].0).count();
        let rank = at as f64 + (same as f64 + 1.0) / 2.0;
        ranks += rank * all[at..at + same].iter().filter(|v| v.1).count() as f64;
        ties += (same as f64).powi(3) - same as f64;
        at += same;
    }
    let u = ranks - n * (n + 1.0) / 2.0;
    let variance = n * m / 12.0 * ((total + 1.0) - ties / (total * (total - 1.0)));
    if variance <= 0.0 {
        return 1.0;
    }
    let z = ((u - n * m / 2.0).abs() - 0.5).max(0.0) / variance.sqrt();
    two_sided(z)
}

/// The probability of a standard normal value further from 0 than `z`
/// (Abramowitz and Stegun 7.1.26, error below 1.5e-7).
fn two_sided(z: f64) -> f64 {
    let x = z / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    (poly * (-x * x).exp()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rank_test_gives_what_is_computed_by_hand() {
        // By hand: only 8 is above anything (5, 6 and 7), so U = 3 of 25;
        // z = (12.5 - 3 - 0.5) / sqrt(5 * 5 * 11 / 12) = 1.88004, of which a
        // table of the normal distribution gives p = 0.0601.
        let p = mann_whitney(&[1, 2, 3, 4, 8], &[5, 6, 7, 9, 10]);
        assert!((p - 0.060_1).abs() < 1e-4, "{p}");
        // All equal: nothing can be said.
        assert_eq!(mann_whitney(&[4, 4, 4], &[4, 4, 4]), 1.0);
        // It does not matter which comes first.
        let (a, b) = ([3, 5, 5, 9, 12, 14], [5, 8, 13, 15, 16]);
        assert!((mann_whitney(&a, &b) - mann_whitney(&b, &a)).abs() < 1e-12);
    }

    #[test]
    fn the_normal_tail_is_that_of_the_tables() {
        for (z, p) in [
            (0.0, 1.0),
            (1.0, 0.317_311),
            (1.959_964, 0.05),
            (3.0, 0.002_700),
        ] {
            assert!((two_sided(z) - p).abs() < 2e-6, "{z}");
        }
    }
}
