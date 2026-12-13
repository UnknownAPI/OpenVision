//! `ov plan`, `ov profile`, `ov bench`, `ov bench-compare`: what a workflow
//! does with its time (ADR 0073, 0076).

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ov_core::{InterfaceId, MemoryUse, Registry, Value};
use ov_engine::{
    BenchOptions, BenchmarkRecord, Executor, MemoryProfile, PlanDescription, PreparationBench,
    Profile, ProfileObserver, RunOptions, RunStatus, Stats, Verdict, Waits, Workflow,
    benchmark_preparation, chrome_trace, compare_records, compile, describe_diagnostic,
    run_benchmark,
};
use serde::Serialize;

use crate::{Failure, RunArgs, millis, prepare, print_json, print_report, read};

#[derive(clap::Args)]
pub struct PlanArgs {
    workflow: PathBuf,
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct ProfileArgs {
    workflow: PathBuf,
    #[command(flatten)]
    run: RunArgs,
    /// Runs executed before the one that is profiled: the engine learns from
    /// them what is worth a thread, and caches of the system fill.
    #[arg(long, default_value_t = 3)]
    warmup: u32,
    /// Also write the run as a Trace Event file, which the trace viewers of
    /// browsers and Perfetto open. Must not exist.
    #[arg(long, value_name = "FILE")]
    trace_file: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct BenchArgs {
    workflow: PathBuf,
    #[command(flatten)]
    run: RunArgs,
    /// Measured runs.
    #[arg(long, default_value_t = 100)]
    iterations: u32,
    /// Unmeasured runs executed first.
    #[arg(long, default_value_t = 10)]
    warmup: u32,
    /// Keep the measurements as the next numbered record in this directory.
    #[arg(long, value_name = "DIR")]
    record: Option<PathBuf>,
    /// What the record is called: a commit, a change.
    #[arg(long, default_value = "", requires = "record")]
    label: String,
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct CompareArgs {
    /// A record written with `ov bench --record`.
    before: PathBuf,
    after: PathBuf,
    #[arg(long)]
    pub json: bool,
}

pub fn plan(registry: &Registry, args: &PlanArgs) -> Result<ExitCode, Failure> {
    let workflow = Workflow::load(&args.workflow)?;
    let result = compile(&workflow, registry);
    for diagnostic in &result.diagnostics {
        eprintln!("{}", describe_diagnostic(&workflow, diagnostic));
    }
    let Some(plan) = result.plan else {
        return Err(Failure(format!(
            "workflow `{}` is invalid",
            args.workflow.display()
        )));
    };
    let description = plan.describe();
    if args.json {
        print_json("openvision.plan", &description)?;
        return Ok(ExitCode::SUCCESS);
    }
    println!("identity  {}", description.identity);
    println!("made with {}", description.made_with);
    println!(
        "{} steps, at most {} at the same time; at most {} operations and {} iterations",
        description.steps.len(),
        description.widest_stage,
        description.most_operations,
        description.most_iterations
    );
    print_steps(&description, 0);
    Ok(ExitCode::SUCCESS)
}

fn print_steps(plan: &PlanDescription, depth: usize) {
    let indent = "  ".repeat(depth);
    for step in &plan.steps {
        let mut line = format!(
            "{indent}{:>3}  {}  ({})",
            step.stage, step.node, step.node_type
        );
        if !step.waits.is_empty() {
            let waits: Vec<String> = (step.waits.iter())
                .map(|wait| match wait.why {
                    Waits::Needs => wait.node.to_string(),
                    Waits::Effects => format!("{} [effects]", wait.node),
                })
                .collect();
            line.push_str(&format!("  after {}", waits.join(", ")));
        }
        if let Some(reason) = step.not_kept {
            line.push_str(&format!("  never reused: {reason:?}"));
        }
        if let Some(apart) = step.iterations_apart {
            line.push_str(if apart {
                "  iterations at the same time"
            } else {
                "  iterations in turn"
            });
        }
        println!("{line}");
        for body in &step.bodies {
            println!("{indent}     {}: {}", body.role, body.subgraph);
            if !body.once.is_empty() {
                let once: Vec<&str> = body.once.iter().map(|node| node.as_str()).collect();
                println!("{indent}     once per loop: {}", once.join(", "));
            }
            print_steps(&body.plan, depth + 3);
        }
    }
}

/// A run that is watched for what its values hold. Returns its profile and
/// whether it completed.
fn watch(
    executor: &mut Executor,
    inputs: &BTreeMap<InterfaceId, Value>,
    options: &RunOptions,
) -> (Profile, ov_engine::ExecutionReport) {
    let mut observer = ProfileObserver::new();
    let report = executor.run_observed(inputs, options, &mut observer);
    (
        Profile::new(executor.plan(), &report, Some(&observer)),
        report,
    )
}

pub fn profile(registry: &Registry, args: &ProfileArgs) -> Result<ExitCode, Failure> {
    let (mut executor, inputs, options) = prepare(registry, &args.workflow, &args.run)?;
    for _ in 0..args.warmup {
        executor.run(&inputs, &options);
    }
    // Times from a run nobody watched: looking at values costs time.
    let report = executor.run(&inputs, &options);
    let mut profile = Profile::new(executor.plan(), &report, None);
    let (watched, _) = watch(&mut executor, &inputs, &options);
    profile.memory = watched.memory;
    for node in &mut profile.nodes {
        node.output_memory = (watched.nodes.iter())
            .find(|other| other.path == node.path)
            .and_then(|other| other.output_memory);
    }
    profile
        .not_measured
        .retain(|missing| missing.what != "memory of values");
    if let Some(path) = &args.trace_file {
        write_new(path, &serde_json::to_string(&chrome_trace(&report))?)?;
        eprintln!("trace written to {}", path.display());
    }
    if args.json {
        print_json("openvision.profile", &profile)?;
    } else {
        print_profile(&profile);
    }
    Ok(if profile.status == RunStatus::Completed {
        ExitCode::SUCCESS
    } else {
        print_report(&report);
        ExitCode::from(1)
    })
}

fn ms(nanoseconds: u64) -> String {
    format!("{:.3}", nanoseconds as f64 / 1e6)
}

fn mib(bytes: u64) -> String {
    format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
}

fn print_profile(profile: &Profile) {
    println!(
        "total {} ms on {} thread(s); nodes were executing for {} ms, the engine took {} ms",
        ms(profile.total_ns),
        profile.threads,
        ms(profile.busy_ns),
        ms(profile.engine_ns)
    );
    println!(
        "work {} ms, {:.2} nodes at the same time on average; \
         the longest way takes {} ms, so threads make this at most {:.2} times faster than in turn",
        ms(profile.work_ns),
        profile.parallelism,
        ms(profile.longest_path_ns),
        profile.speedup_limit
    );
    let path: Vec<String> = (profile.critical_path.iter())
        .map(|step| format!("{} {}", step.node, ms(step.duration_ns)))
        .collect();
    println!("longest way: {}", path.join(" > "));
    println!(
        "\n{:<40} {:>6} {:>10} {:>10} {:>10} {:>10}  type",
        "node", "runs", "own ms", "median ms", "max ms", "copied"
    );
    const SHOWN: usize = 30;
    for node in profile.nodes.iter().take(SHOWN) {
        println!(
            "{:<40} {:>6} {:>10} {:>10} {:>10} {:>10}  {}",
            node.path,
            node.executions,
            ms(node.own_work_ns),
            ms(node.median_ns),
            ms(node.max_ns),
            mib(node.copies.total()),
            node.node_type
        );
    }
    if profile.nodes.len() > SHOWN {
        println!("… {} more (--json has all)", profile.nodes.len() - SHOWN);
    }
    if let Some(memory) = &profile.memory {
        let row = |label: &str, used: MemoryUse| {
            println!(
                "{label:<12} {:>12} in memory, {:>12} if nothing were shared",
                mib(used.backing_bytes),
                mib(used.logical_bytes)
            );
        };
        println!("\nvalues of the run");
        row("images", memory.images);
        row("tensors", memory.tensors);
        row("structures", memory.structures);
        row("extensions", memory.extensions);
        row("together", memory.total);
        if memory.unmeasured > 0 {
            println!(
                "{} values of extensions do not say what they hold",
                memory.unmeasured
            );
        }
    }
    for missing in &profile.not_measured {
        println!("not measured: {} ({})", missing.what, missing.reason);
    }
}

pub fn bench(registry: &Registry, args: &BenchArgs) -> Result<ExitCode, Failure> {
    let path = &args.workflow;
    let (mut executor, inputs, options) = prepare(registry, path, &args.run)?;
    let preparation = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| benchmark_preparation(&text, registry, args.iterations));
    let measured = BenchOptions {
        warmup: args.warmup,
        iterations: args.iterations,
    };
    let report = match run_benchmark(&mut executor, &inputs, &options, measured) {
        Ok(report) => report,
        Err(ov_engine::BenchError::RunFailed { run, report }) => {
            print_report(&report);
            eprintln!("error: run {run} did not complete; nothing was measured");
            return Ok(ExitCode::from(1));
        }
        Err(error) => return Err(error.into()),
    };
    if let Some(directory) = &args.record {
        let memory: Option<MemoryProfile> = watch(&mut executor, &inputs, &options).0.memory;
        let name = Workflow::load(path)?.name;
        let plan = executor.plan();
        let record =
            BenchmarkRecord::new(&args.label, &name, plan, &inputs, &options, &report, memory);
        let file = keep(directory, &record)?;
        eprintln!("kept as {}", file.display());
    }
    if args.json {
        #[derive(Serialize)]
        struct Output<'a> {
            #[serde(flatten)]
            report: &'a ov_engine::BenchReport,
            preparation: &'a Option<PreparationBench>,
        }
        print_json(
            "openvision.benchmark",
            &Output {
                report: &report,
                preparation: &preparation,
            },
        )?;
        return Ok(ExitCode::SUCCESS);
    }
    println!(
        "{} measured runs after {} warm-up runs",
        report.iterations, report.warmup
    );
    println!(
        "{:<28} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12}",
        "", "min", "mean", "median", "p95", "p99", "max"
    );
    for node in &report.nodes {
        row(node.node.as_str(), &node.stats);
    }
    row("(engine overhead)", &report.overhead);
    row("total", &report.total);
    if let Some(preparation) = &preparation {
        println!(
            "one-time preparation ({} repetitions)",
            preparation.iterations
        );
        row("parse document", &preparation.parse);
        row("validate and plan", &preparation.compile);
        row("create node objects", &preparation.instantiate);
    }
    Ok(ExitCode::SUCCESS)
}

fn row(label: &str, stats: &Stats) {
    println!(
        "{:<28} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12}",
        label,
        millis(stats.min_ns as f64),
        millis(stats.mean_ns),
        millis(stats.median_ns as f64),
        millis(stats.p95_ns as f64),
        millis(stats.p99_ns as f64),
        millis(stats.max_ns as f64),
    );
}

fn write_new(path: &Path, text: &str) -> Result<(), Failure> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path);
    match file.and_then(|mut file| file.write_all(text.as_bytes())) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(Failure {
            code: "resource-exists".into(),
            message: format!("`{}` exists", path.display()),
        }),
        Err(error) => Err(Failure(format!("`{}`: {error}", path.display()))),
    }
}

/// Writes the record under the next number: `b0001.json`, `b0002.json`, …
fn keep(directory: &Path, record: &BenchmarkRecord) -> Result<PathBuf, Failure> {
    std::fs::create_dir_all(directory)
        .map_err(|error| Failure(format!("`{}`: {error}", directory.display())))?;
    let mut last = 0u32;
    for entry in std::fs::read_dir(directory)
        .map_err(|error| Failure(format!("`{}`: {error}", directory.display())))?
        .flatten()
    {
        let name = entry.file_name();
        let number = (name.to_str())
            .and_then(|name| name.strip_prefix('b')?.strip_suffix(".json")?.parse().ok());
        last = last.max(number.unwrap_or(0));
    }
    let file = directory.join(format!("b{:04}.json", last.saturating_add(1)));
    write_new(&file, &(serde_json::to_string_pretty(record)? + "\n"))?;
    Ok(file)
}

pub fn compare(args: &CompareArgs) -> Result<ExitCode, Failure> {
    let record = |path: &Path| {
        BenchmarkRecord::from_json(&read(path)?).map_err(|message| Failure {
            code: "not-a-benchmark-record".into(),
            message: format!("`{}`: {message}", path.display()),
        })
    };
    let (before, after) = (record(&args.before)?, record(&args.after)?);
    let comparison = compare_records(&before, &after)
        .ok_or_else(|| Failure("a record holds no measurement".into()))?;
    if args.json {
        print_json("openvision.benchmark-comparison", &comparison)?;
    } else {
        for warning in &comparison.warnings {
            println!(
                "not directly comparable, {}: {} / {}\n    {}",
                warning.what, warning.before, warning.after, warning.meaning
            );
        }
        println!(
            "{:<28} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12}",
            "", "min", "mean", "median", "p95", "p99", "max"
        );
        row("before", &comparison.before);
        row("after", &comparison.after);
        let verdict = match comparison.verdict {
            Verdict::Faster => "faster",
            Verdict::Slower => "slower",
            Verdict::NoDifferenceShown => "no difference shown",
            Verdict::TooFewMeasurements => "too few measurements to tell",
        };
        println!(
            "median × {:.3}, p = {:.4}: {verdict}",
            comparison.ratio, comparison.p
        );
    }
    Ok(if comparison.verdict == Verdict::Slower {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}
