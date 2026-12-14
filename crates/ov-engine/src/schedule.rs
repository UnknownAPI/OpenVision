//! Runs the steps of one graph, one after the other or several at a time
//! (ADR 0074).
//!
//! There is one way to run a step ([`invoke`]) and one place that knows what
//! a graph holds while it runs ([`GraphState`]). Sequentially the two take
//! turns. In parallel the state is on a board every thread of the run works
//! from: a thread takes a step whose dependencies are met, runs it without
//! holding the board, puts the result back and takes the next. The thread that
//! called the engine always works itself; others are invited when a second
//! step is ready that is worth a thread, and only if the process has one free.
//!
//! What cannot be seen in a result: which thread ran a step, and in which
//! order independent steps ran. What is kept: reports are in the order of the
//! plan; a step with effects starts after everything before it in the plan that
//! has effects or looks at files, and the other way round; a failure skips what
//! depends on it and nothing else.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use ov_core::memory::{Copies, copies_of_thread};
use ov_core::{
    ContentKey, ExecContext, KeyBuilder, Node, NodeError, NodeErrorKind, PortId, Value, content_key,
};

use crate::cache::{Cache, CacheOutcome, Files, Kept, NotKept, Ticket};
use crate::compile::{Plan, Source, Step, VariableKind};
use crate::debug::{BreakWhen, FrameValues, Reached};
use crate::execute::{
    EffectPolicy, Host, NestedRun, NodeReport, NodeStatus, RunObserver, Shared, SkipReason,
    TraceLevel, gather_inputs, panic_message, replacement,
};

/// Work that takes less than this is not worth another thread.
pub(crate) const WORTH_A_THREAD: u64 = 50_000;

/// The values a graph starts from.
pub(crate) struct Prepared {
    pub inputs: Vec<Option<Value>>,
    /// How the inputs are recognised; absent: by their content.
    pub input_keys: Vec<Option<ContentKey>>,
    /// The values of configuration variables, `None` for the others.
    pub variables: Vec<Option<Result<Value, String>>>,
    /// Nothing runs unless the values supplied are usable.
    pub usable: bool,
    /// The steps asked for, when not all are.
    pub wanted: Option<Vec<bool>>,
    /// What some of the steps gave before and will give again.
    pub known: Option<Arc<Known>>,
    /// Keep every value until the graph is done.
    pub keeps: bool,
}

/// What steps that give the same in every iteration of a loop gave in the
/// first, by the index of the step.
pub(crate) type Known = BTreeMap<usize, (Kept, Option<ContentKey>)>;

/// The values of one run of a graph: node outputs, inputs and variables.
pub(crate) struct RunValues {
    pub plan: Arc<Plan>,
    pub slots: Vec<Option<Value>>,
    pub inputs: Vec<Option<Value>>,
    /// `None` until evaluated. A variable is evaluated at most once per run
    /// and a failure is remembered like a value.
    pub variable_values: Vec<Option<Result<Value, String>>>,
}

impl RunValues {
    pub fn read(&mut self, source: &Source) -> Result<Value, String> {
        match source {
            Source::Const(value) => Ok(value.clone()),
            Source::Slot(slot) => self
                .slots
                .get(*slot)
                .cloned()
                .flatten()
                .ok_or_else(|| "the source node produced no value".to_owned()),
            Source::WorkflowInput(index) => self
                .inputs
                .get(*index)
                .cloned()
                .flatten()
                .ok_or_else(|| "the workflow input has no value".to_owned()),
            Source::Variable(index) => self.variable(*index),
            Source::Expression(expression) => expression
                .compiled
                .evaluate(&mut |source: &Source| self.read(source))
                .map_err(|error| format!("expression: {}", error.describe(&expression.text))),
        }
    }

    /// Evaluates a variable and everything it reads, without recursion: the
    /// length of a chain of variables is under the author's control.
    fn variable(&mut self, index: usize) -> Result<Value, String> {
        let plan = Arc::clone(&self.plan);
        let variables = &plan.variables;
        let mut pending = vec![index];
        while let Some(&current) = pending.last() {
            let Some(decl) = variables.get(current) else {
                return Err("the plan refers to a variable it does not contain".to_owned());
            };
            if matches!(self.variable_values.get(current), Some(Some(_))) {
                pending.pop();
                continue;
            }
            let unevaluated: Vec<usize> = decl
                .reads
                .iter()
                .copied()
                .filter(|read| matches!(self.variable_values.get(*read), Some(None)))
                .collect();
            if !unevaluated.is_empty() {
                pending.extend(unevaluated);
                continue;
            }
            let result = match &decl.kind {
                VariableKind::Computed { source, conversion } => {
                    self.read_direct(source).and_then(|value| match conversion {
                        Some(conversion) => conversion.apply(&value).map_err(|error| error.message),
                        None => Ok(value),
                    })
                }
                VariableKind::Constant
                | VariableKind::Configuration { .. }
                | VariableKind::State { .. } => Err("the variable has no value".to_owned()),
            }
            .map_err(|message| format!("variable `{}`: {message}", decl.id));
            if let Some(entry) = self.variable_values.get_mut(current) {
                *entry = Some(result);
            }
            pending.pop();
        }
        match self.variable_values.get(index) {
            Some(Some(result)) => result.clone(),
            _ => Err("the variable was not evaluated".to_owned()),
        }
    }

    /// Reads a source whose variables have all been evaluated.
    fn read_direct(&mut self, source: &Source) -> Result<Value, String> {
        match source {
            Source::Variable(index) => match self.variable_values.get(*index) {
                Some(Some(result)) => result.clone(),
                _ => Err("the variable was not evaluated".to_owned()),
            },
            other => self.read(other),
        }
    }
}

/// What a graph holds while it runs.
pub(crate) struct GraphState {
    pub values: RunValues,
    /// One per step that ran or was skipped.
    pub reports: Vec<Option<NodeReport>>,
    pub cancelled: bool,
    usable: bool,
    wanted: Option<Vec<bool>>,
    known: Option<Arc<Known>>,
    /// The key of each step that has one (empty without a cache).
    step_keys: Vec<Option<ContentKey>>,
    /// How many still need what each step made: later steps, and the observer
    /// until it has been shown; `Plan::uses` at first.
    uses: Vec<usize>,
    /// Values stay until the graph is done: a debugger may ask for them, or
    /// the next iteration.
    keeps: bool,
    /// How the value of each slot, input and state variable is recognised
    /// (empty without a cache); the outer `None`: not asked yet.
    slot_keys: Vec<Option<ContentKey>>,
    input_keys: Vec<Option<Option<ContentKey>>>,
    variable_keys: Vec<Option<Option<ContentKey>>>,
}

/// A step about to run, with everything it needs.
struct Invocation {
    index: usize,
    inputs: Result<Vec<(PortId, Value)>, NodeError>,
    input_keys: Vec<Option<ContentKey>>,
    /// When its last dependency was met, since the start of the run.
    ready: Duration,
    ticket: Option<Ticket>,
}

/// What came of it.
struct Finished {
    index: usize,
    result: Result<Vec<(usize, Value)>, NodeError>,
    texts: BTreeMap<PortId, String>,
    ready: Duration,
    started: Duration,
    duration: Duration,
    exclusive: Duration,
    thread: u32,
    copies: Copies,
    nested: Vec<NestedRun>,
    nested_omitted: u64,
    omitted_diagnostics: Vec<PortId>,
    ticket: Option<Ticket>,
    files: Files,
}

impl GraphState {
    pub fn new(plan: &Arc<Plan>, prepared: Prepared, keyed: bool) -> Self {
        let keys = |count: usize| if keyed { count } else { 0 };
        let mut input_keys: Vec<Option<Option<ContentKey>>> = prepared
            .input_keys
            .into_iter()
            .map(|k| k.map(Some))
            .collect();
        input_keys.resize(keys(prepared.inputs.len()), None);
        Self {
            reports: (0..plan.steps.len()).map(|_| None).collect(),
            slot_keys: vec![None; keys(plan.slot_count)],
            input_keys,
            variable_keys: vec![None; keys(plan.variables.len())],
            values: RunValues {
                plan: Arc::clone(plan),
                slots: vec![None; plan.slot_count],
                inputs: prepared.inputs,
                variable_values: prepared.variables,
            },
            cancelled: false,
            usable: prepared.usable,
            wanted: prepared.wanted,
            known: prepared.known,
            step_keys: vec![None; keys(plan.steps.len())],
            uses: plan.uses.clone(),
            keeps: prepared.keeps,
        }
    }

    /// The step is done or skipped: what only it still needed can go.
    fn done_with(&mut self, index: usize) {
        let RunValues { plan, slots, .. } = &mut self.values;
        for dep in &plan.steps[index].deps {
            release(&plan.steps[*dep], &mut self.uses[*dep], slots, self.keeps);
        }
    }

    /// The observer has seen the step.
    fn seen(&mut self, index: usize) {
        let RunValues { plan, slots, .. } = &mut self.values;
        release(&plan.steps[index], &mut self.uses[index], slots, self.keeps);
    }

    /// What `steps` gave, if all of the graph ran well.
    pub fn known_of(&mut self, steps: &[bool]) -> Option<Known> {
        let plan = Arc::clone(&self.values.plan);
        let mut known = Known::new();
        for (index, _) in steps.iter().enumerate().filter(|(_, fixed)| **fixed) {
            let report = self.reports[index].as_ref()?;
            if report.status != NodeStatus::Ok {
                return None;
            }
            let outputs = plan.steps[index]
                .outputs
                .iter()
                .map(|output| Some((output.port.clone(), self.values.slots[output.slot].clone()?)))
                .collect::<Option<_>>()?;
            let kept = Kept {
                outputs,
                nested: report.nested.clone(),
                nested_omitted: report.nested_omitted,
                omitted_diagnostics: report.omitted_diagnostics.clone(),
                cost: report.duration,
            };
            let key = self.step_keys.get(index).copied().flatten();
            known.insert(index, (kept, key));
        }
        (!known.is_empty()).then_some(known)
    }

    fn skip(&mut self, index: usize, reason: SkipReason) {
        let step = &self.values.plan.steps[index];
        self.reports[index] = Some(NodeReport::skipped(
            step.node.clone(),
            step.node_type.clone(),
            reason,
        ));
    }

    /// Why a step does not run, if it does not.
    fn blocked(&mut self, index: usize, host: &Host) -> Option<SkipReason> {
        let shared = &host.shared;
        let plan = Arc::clone(&self.values.plan);
        let step = &plan.steps[index];
        if self.wanted.as_ref().is_some_and(|wanted| !wanted[index]) {
            return Some(SkipReason::NotRequested);
        }
        if !self.usable {
            return Some(SkipReason::InvalidInputs);
        }
        self.cancelled = self.cancelled || shared.cancel.is_cancelled();
        if self.cancelled {
            return Some(SkipReason::Cancelled);
        }
        let failed = step.deps.iter().any(|dep| {
            self.reports[*dep]
                .as_ref()
                .is_none_or(|report| report.status != NodeStatus::Ok)
        });
        if failed {
            return Some(SkipReason::Dependency);
        }
        // One whose inputs are asked for will not run.
        let probed =
            host.depth == 0 && (shared.probe.as_ref()).is_some_and(|probe| probe.is_of(&step.node));
        (step.capabilities.side_effects && shared.effects == EffectPolicy::Refuse && !probed)
            .then_some(SkipReason::EffectsRefused)
    }

    fn ready_since(&self, index: usize, began: Duration) -> Duration {
        self.values.plan.steps[index]
            .waits
            .iter()
            .filter_map(|dep| self.reports[*dep].as_ref())
            .filter(|report| report.status != NodeStatus::Skipped)
            .map(|report| report.started + report.duration)
            .fold(began, Duration::max)
    }

    /// Gathers what a step needs. `None`: it does not run, its report is
    /// there (skipped, or taken from the cache).
    fn prepare(&mut self, index: usize, host: &Host, began: Duration) -> Option<Invocation> {
        if let Some(reason) = self.blocked(index, host) {
            self.skip(index, reason);
            return None;
        }
        self.prepare_unblocked(index, host, began)
    }

    fn prepare_unblocked(
        &mut self,
        index: usize,
        host: &Host,
        began: Duration,
    ) -> Option<Invocation> {
        let plan = Arc::clone(&self.values.plan);
        let step = &plan.steps[index];
        let ready = self.ready_since(index, began);
        if let Some((kept, key)) = self.known.as_ref().and_then(|known| known.get(&index)) {
            let (kept, key, now) = (kept.clone(), *key, host.shared.elapsed());
            self.reuse(index, kept, key, ready, now, host, CacheOutcome::Invariant);
            return None;
        }
        let inputs = host
            .shared
            .charge()
            .and_then(|()| gather_inputs(step, &mut self.values));
        let inputs = match &host.shared.probe {
            Some(probe) if host.depth == 0 => inputs.and_then(|i| probe.stop(&step.node, i)),
            _ => inputs,
        };
        let mut input_keys = Vec::new();
        let mut ticket = None;
        if let (Some(cache), Ok(gathered)) = (&host.shared.cache, &inputs) {
            input_keys = step
                .inputs
                .iter()
                .zip(gathered)
                .map(|(input, (_, value))| self.key_of_input(input, value))
                .collect();
            let asked = host.shared.elapsed();
            match ask(cache, &plan, index, &input_keys, host) {
                Ok((kept, key)) => {
                    self.reuse(
                        index,
                        kept,
                        Some(key),
                        ready,
                        asked,
                        host,
                        CacheOutcome::Reused,
                    );
                    return None;
                }
                Err(refused) => ticket = Some(refused),
            }
        }
        Some(Invocation {
            index,
            inputs,
            input_keys,
            ready,
            ticket,
        })
    }

    /// Fills a step's outputs with a result that was kept.
    #[allow(clippy::too_many_arguments)]
    fn reuse(
        &mut self,
        index: usize,
        kept: Kept,
        key: Option<ContentKey>,
        ready: Duration,
        asked: Duration,
        host: &Host,
        why: CacheOutcome,
    ) {
        let plan = Arc::clone(&self.values.plan);
        let step = &plan.steps[index];
        for output in &step.outputs {
            if let Some((_, value)) = kept.outputs.iter().find(|(port, _)| *port == output.port) {
                self.values.slots[output.slot] = Some(value.clone());
            }
        }
        self.known_by(index, key);
        self.write_variable(step);
        let duration = host.shared.elapsed().saturating_sub(asked);
        let mut report = NodeReport::skipped(
            step.node.clone(),
            step.node_type.clone(),
            SkipReason::Dependency,
        );
        report.skipped = None;
        report.status = NodeStatus::Ok;
        report.ready = ready;
        report.started = asked;
        report.duration = duration;
        report.exclusive_duration = duration;
        report.thread = host.thread();
        report.nested = kept.nested;
        report.nested_omitted = kept.nested_omitted;
        report.omitted_diagnostics = kept.omitted_diagnostics;
        report.cache = Some(why);
        if host.shared.trace.level == TraceLevel::Debug {
            report.outputs = texts(
                kept.outputs.iter().map(|(port, value)| (port, value)),
                host.shared.trace.max_value_chars,
            );
        }
        if host.depth > 0 && host.shared.trace.keep_nested_values {
            report.values = kept.outputs;
        }
        self.reports[index] = Some(report);
    }

    /// Notes the key a step and what it made are known by.
    fn known_by(&mut self, index: usize, key: Option<ContentKey>) {
        let Some(entry) = self.step_keys.get_mut(index) else {
            return;
        };
        *entry = key;
        if let Some(key) = &key {
            for output in &self.values.plan.steps[index].outputs {
                self.slot_keys[output.slot] = Some(output_key(key, &output.port));
            }
        }
    }

    /// A `set`: the variable now holds what the node produced.
    fn write_variable(&mut self, step: &Step) {
        let (Some(variable), Some(output)) = (step.writes, step.outputs.first()) else {
            return;
        };
        let written = self.values.slots.get(output.slot).cloned().flatten();
        if let (Some(value), Some(entry)) = (written, self.values.variable_values.get_mut(variable))
        {
            *entry = Some(Ok(value));
            if let Some(key) = self.variable_keys.get_mut(variable) {
                *key = Some(self.slot_keys[output.slot]);
            }
        }
    }

    fn store(&mut self, finished: Finished, host: &Host) {
        let plan = Arc::clone(&self.values.plan);
        let step = &plan.steps[finished.index];
        plan.costs[finished.index].store(
            crate::execute::nanos(finished.duration).max(1),
            Ordering::Relaxed,
        );
        let mut cache = None;
        let (status, error) = match finished.result {
            Ok(outputs) => {
                let key = (finished.ticket.as_ref())
                    .and_then(|ticket| ticket.key)
                    .map(|key| finished.files.key(&key));
                for (slot, value) in outputs {
                    self.values.slots[slot] = Some(value);
                }
                self.known_by(finished.index, key);
                self.write_variable(step);
                if let (Some(ticket), Some(store)) = (finished.ticket, &host.shared.cache) {
                    let outputs = || {
                        step.outputs
                            .iter()
                            .filter_map(|output| {
                                let value = self.values.slots[output.slot].clone()?;
                                Some((output.port.clone(), value))
                            })
                            .collect()
                    };
                    let kept = || Kept {
                        outputs: outputs(),
                        nested: finished.nested.clone(),
                        nested_omitted: finished.nested_omitted,
                        omitted_diagnostics: finished.omitted_diagnostics.clone(),
                        cost: finished.duration,
                    };
                    cache = Some(store.keep(ticket, kept, finished.duration, finished.files));
                }
                (NodeStatus::Ok, None)
            }
            Err(error) => {
                if error.kind == NodeErrorKind::Cancelled {
                    self.cancelled = true;
                }
                (NodeStatus::Failed, Some(error))
            }
        };
        let values =
            if status == NodeStatus::Ok && host.depth > 0 && host.shared.trace.keep_nested_values {
                step.outputs
                    .iter()
                    .filter_map(|output| {
                        Some((output.port.clone(), self.values.slots[output.slot].clone()?))
                    })
                    .collect()
            } else {
                Vec::new()
            };
        self.reports[finished.index] = Some(NodeReport {
            node: step.node.clone(),
            node_type: step.node_type.clone(),
            status,
            ready: finished.ready,
            started: finished.started,
            duration: finished.duration,
            exclusive_duration: finished.exclusive,
            thread: finished.thread,
            copies: finished.copies,
            skipped: None,
            cache,
            error,
            outputs: finished.texts,
            nested: finished.nested,
            nested_omitted: finished.nested_omitted,
            omitted_diagnostics: if status == NodeStatus::Ok {
                finished.omitted_diagnostics
            } else {
                Vec::new()
            },
            values,
        });
    }

    /// How the value an input receives is recognised: by what made it, or by
    /// its content when it came from outside the run.
    fn key_of_input(
        &mut self,
        input: &crate::compile::StepInput,
        value: &Value,
    ) -> Option<ContentKey> {
        let key = match &input.source {
            Source::Const(constant) => *input.constant.get_or_init(|| content_key(constant)),
            other => self.key_of(other, value),
        }?;
        Some(match &input.conversion {
            // The conversion of a type pair belongs to the registry the plan
            // was made with.
            Some(conversion) => KeyBuilder::new("converted")
                .key(&key)
                .text(&format!("{conversion:?}"))
                .finish(),
            None => key,
        })
    }

    /// `value` is what the source held when it was read.
    fn key_of(&mut self, source: &Source, value: &Value) -> Option<ContentKey> {
        match source {
            Source::Const(constant) => content_key(constant),
            Source::Slot(slot) => {
                let known = self.slot_keys.get(*slot).copied().flatten();
                if known.is_some() {
                    return known;
                }
                // Made by a step that cannot be recognised (it has state or
                // effects): what it made may be.
                let key = content_key(value);
                if let Some(entry) = self.slot_keys.get_mut(*slot) {
                    *entry = key;
                }
                key
            }
            Source::WorkflowInput(index) => {
                let known = self.input_keys.get(*index).copied().flatten();
                known.unwrap_or_else(|| {
                    let key = content_key(value);
                    if let Some(entry) = self.input_keys.get_mut(*index) {
                        *entry = Some(key);
                    }
                    key
                })
            }
            Source::Variable(index) => {
                if let Some(known) = self.variable_keys.get(*index).copied().flatten() {
                    return known;
                }
                let plan = Arc::clone(&self.values.plan);
                let key = match plan.variables.get(*index).map(|decl| &decl.kind) {
                    Some(VariableKind::Computed { source, conversion }) => {
                        let read = self.values.read(source).ok()?;
                        let key = self.key_of(source, &read)?;
                        Some(match conversion {
                            Some(conversion) => KeyBuilder::new("converted")
                                .key(&key)
                                .text(&format!("{conversion:?}"))
                                .finish(),
                            None => key,
                        })
                    }
                    _ => content_key(value),
                };
                if let Some(entry) = self.variable_keys.get_mut(*index) {
                    *entry = Some(key);
                }
                key
            }
            Source::Expression(expression) => {
                let mut builder = KeyBuilder::new("expression");
                builder.text(&expression.text);
                for reference in expression.compiled.references() {
                    // What an expression does not evaluate may have no value.
                    match self.values.read(reference) {
                        Ok(read) => builder.key(&self.key_of(reference, &read)?),
                        Err(reason) => builder.text(&reason),
                    };
                }
                Some(builder.finish())
            }
        }
    }
}

fn output_key(step: &ContentKey, port: &PortId) -> ContentKey {
    KeyBuilder::new("output")
        .key(step)
        .text(port.as_str())
        .finish()
}

/// Asks the cache for the result of a step.
fn ask(
    cache: &Cache,
    plan: &Plan,
    index: usize,
    inputs: &[Option<ContentKey>],
    host: &Host,
) -> Result<(Kept, ContentKey), Ticket> {
    let step = &plan.steps[index];
    let identity = plan.step_identity(index);
    let key = if let Some(reason) = NotKept::by_nature(step.capabilities) {
        Err(reason)
    } else if inputs.iter().any(Option::is_none) {
        Err(NotKept::UnknownInput)
    } else {
        let mut builder = KeyBuilder::new("step");
        builder
            .key(&identity)
            .number(level_of(step, host) as u64)
            // A relative path means another file elsewhere.
            .text(&host.shared.base_dir.to_string_lossy());
        if !step.bodies.is_empty() {
            // What is kept of the subgraph runs is kept with the result.
            let trace = &host.shared.trace;
            builder
                .number(trace.level as u64)
                .number(u64::from(trace.keep_nested_values))
                .number(trace.max_iterations_per_node as u64);
        }
        for (input, key) in step.inputs.iter().zip(inputs) {
            builder.text(input.port.as_str());
            if let Some(key) = key {
                builder.key(key);
            }
        }
        Ok(builder.finish())
    };
    let ports = step
        .inputs
        .iter()
        .zip(inputs)
        .map(|(input, key)| (input.port.clone(), *key))
        .collect();
    let place = format!("{}{}", host.place, step.node);
    let (kept, files) = cache.look_up(&place, identity, ports, key)?;
    host.named(files.paths().cloned());
    // Found under this key, so there is one.
    let key = files.key(&key.unwrap_or(identity));
    Ok((kept, key))
}

fn texts<'a>(
    outputs: impl Iterator<Item = (&'a PortId, &'a Value)>,
    limit: usize,
) -> BTreeMap<PortId, String> {
    outputs
        .map(|(port, value)| {
            let text = value.to_string();
            let text = match text.char_indices().nth(limit) {
                Some((end, _)) => format!("{}…", &text[..end]),
                None => text,
            };
            (port.clone(), text)
        })
        .collect()
}

/// The level a step runs at: a diagnostic output something reads is filled at
/// any level.
fn level_of(step: &Step, host: &Host) -> ov_core::DiagnosticLevel {
    step.required_diagnostics
        .map_or(host.shared.diagnostics, |required| {
            required.max(host.shared.diagnostics)
        })
}

/// Runs one step. Nothing of the graph is needed or held meanwhile.
fn invoke(plan: &Plan, node: &mut Box<dyn Node>, invocation: Invocation, host: &Host) -> Finished {
    let Invocation {
        index,
        inputs,
        input_keys,
        ready,
        ticket,
    } = invocation;
    let step = &plan.steps[index];
    let shared = &host.shared;
    *host.input_keys.borrow_mut() = input_keys;
    if shared.cache.is_some() && !step.bodies.is_empty() {
        *host.current.borrow_mut() = Some(step.node.clone());
    }
    let level = level_of(step, host);
    let mut produced: Vec<(PortId, Value)> = Vec::with_capacity(step.outputs.len());
    let mut named = Vec::new();
    // What the steps before this one read is not what this one reads.
    let of_others = host.take_files();
    let paused_before = shared.paused();
    let copies = copies_of_thread();
    // Only a result that may be kept has to know when it began.
    let began = ticket.as_ref().map(|_| SystemTime::now());
    let clock = Instant::now();
    let started = shared.at(clock);
    let result = inputs.and_then(|inputs| {
        let ctx = ExecContext::new(&inputs, &mut produced, &shared.cancel, &shared.base_dir)
            .with_output_types(&step.output_types)
            .with_overlays(&plan.overlays)
            .with_structures(&plan.structures)
            .with_inference_backends(&plan.backends)
            .with_diagnostics(level)
            .with_host(host);
        // Host resources are reachable only by nodes that declare side
        // effects: what recomputation and effect ordering rely on is then
        // enforced, not trusted.
        let mut ctx = if step.capabilities.side_effects {
            ctx.with_resources(&shared.resources)
        } else {
            ctx.refusing_resources()
        };
        // A panic in extension code fails this node instead of unwinding
        // through the engine and its host.
        let result = match catch_unwind(AssertUnwindSafe(|| node.execute(&mut ctx))) {
            Ok(result) => result,
            Err(payload) => {
                let message = format!("the node panicked: {}", panic_message(&*payload));
                // What the panic left of the node's state is unknown: the
                // instance is not used again.
                *node = replacement(step.factory.as_ref(), &message);
                Err(NodeError::internal(message))
            }
        };
        if shared.cache.is_some() {
            named = ctx.named_files();
        }
        result
    });
    // Pauses inside a subgraph run of this node are not its time.
    let duration = clock
        .elapsed()
        .saturating_sub(shared.paused() - paused_before);
    let files = match began {
        Some(began) => {
            named.extend(host.take_files());
            named.sort();
            named.dedup();
            let files = Files::take(named, began);
            host.named(files.paths().cloned());
            files
        }
        None => Files::default(),
    };
    host.named(of_others);
    let result = result
        .and_then(|()| {
            produced.iter().try_for_each(|(port, value)| match value {
                Value::List(list) => {
                    shared.check_collection(list.len(), &format!("output `{port}`"))
                }
                _ => Ok(()),
            })
        })
        .and_then(|()| check_outputs(step, produced));
    let texts = match &result {
        Ok(outputs) if shared.trace.level == TraceLevel::Debug => texts(
            step.outputs.iter().filter_map(|output| {
                let (_, value) = outputs.iter().find(|(slot, _)| *slot == output.slot)?;
                Some((&output.port, value))
            }),
            shared.trace.max_value_chars,
        ),
        _ => BTreeMap::new(),
    };
    Finished {
        index,
        result,
        texts,
        ready,
        started,
        duration,
        exclusive: duration.saturating_sub(host.nested_time.take()),
        thread: host.thread(),
        copies: copies_of_thread().since(&copies),
        nested: host.nested.take(),
        nested_omitted: host.omitted.take(),
        omitted_diagnostics: step
            .outputs
            .iter()
            .filter(|output| output.diagnostic.is_some_and(|needed| level < needed))
            .map(|output| output.port.clone())
            .collect(),
        ticket,
        files,
    }
}

/// Checks the node honoured its declared outputs; returns them by slot.
fn check_outputs(
    step: &Step,
    mut produced: Vec<(PortId, Value)>,
) -> Result<Vec<(usize, Value)>, NodeError> {
    for (port, _) in &produced {
        if !step.outputs.iter().any(|output| &output.port == port) {
            return Err(NodeError::internal(format!(
                "node type `{}` set undeclared output `{port}`",
                step.node_type
            )));
        }
    }
    let mut outputs = Vec::with_capacity(step.outputs.len());
    for output in &step.outputs {
        let Some(position) = produced.iter().position(|(port, _)| port == &output.port) else {
            return Err(NodeError::internal(format!(
                "node type `{}` did not set output `{}`",
                step.node_type, output.port
            )));
        };
        let (_, value) = produced.swap_remove(position);
        if !value.has_type(&output.ty) {
            return Err(NodeError::internal(format!(
                "node type `{}` set output `{}` to `{}` but declares `{}`",
                step.node_type,
                output.port,
                value.value_type(),
                output.ty
            )));
        }
        if let Err(problem) = output.check.check(&value, &output.ty) {
            return Err(NodeError::internal(format!(
                "node type `{}` set output `{}` to a malformed value: {problem}",
                step.node_type, output.port
            )));
        }
        outputs.push((output.slot, value));
    }
    Ok(outputs)
}

/// The nodes of a graph, and which of them have run since the last cleanup.
#[derive(Default)]
pub(crate) struct Nodes {
    pub objects: Vec<Box<dyn Node>>,
    /// In the order of their first execution.
    executed: Vec<usize>,
    has_run: Vec<bool>,
}

impl Nodes {
    pub fn new(objects: Vec<Box<dyn Node>>) -> Self {
        Self {
            has_run: vec![false; objects.len()],
            executed: Vec::new(),
            objects,
        }
    }

    fn ran(&mut self, index: usize) {
        if !std::mem::replace(&mut self.has_run[index], true) {
            self.executed.push(index);
        }
    }

    pub fn take_executed(&mut self) -> Vec<usize> {
        self.has_run.fill(false);
        std::mem::take(&mut self.executed)
    }
}

/// Runs every step of the plan that is asked for.
pub(crate) fn run(
    plan: &Arc<Plan>,
    nodes: &mut Nodes,
    prepared: Prepared,
    host: &Host,
    observer: &mut dyn RunObserver,
) -> GraphState {
    let state = GraphState::new(plan, prepared, host.shared.cache.is_some());
    let began = host.shared.elapsed();
    match worth_sharing(plan, &state, host) {
        Some(ranks) => in_parallel(plan, nodes, state, host, observer, began, ranks),
        None => in_turn(plan, nodes, state, host, observer, began),
    }
}

fn observe(state: &mut GraphState, index: usize, observer: &mut dyn RunObserver) {
    show(state, index, observer);
    state.seen(index);
}

/// One less needs what `step` made; what nobody needs any more goes. Who else
/// holds it (a cache, the observer, a report) still has it.
fn release(step: &Step, uses: &mut usize, slots: &mut [Option<Value>], keeps: bool) {
    *uses -= 1;
    if *uses == 0 && !keeps {
        for output in &step.outputs {
            slots[output.slot] = None;
        }
    }
}

fn show(state: &GraphState, index: usize, observer: &mut dyn RunObserver) {
    let step = &state.values.plan.steps[index];
    let Some(report) = state.reports[index]
        .as_ref()
        .filter(|report| report.status != NodeStatus::Skipped)
    else {
        return;
    };
    let outputs: Vec<(&PortId, &Value)> = if report.status == NodeStatus::Ok {
        step.outputs
            .iter()
            .filter_map(|output| Some((&output.port, state.values.slots[output.slot].as_ref()?)))
            .collect()
    } else {
        Vec::new()
    };
    observer.node_finished(report, &outputs);
}

/// One step after the other, in the order of the plan.
fn in_turn(
    plan: &Arc<Plan>,
    nodes: &mut Nodes,
    mut state: GraphState,
    host: &Host,
    observer: &mut dyn RunObserver,
    began: Duration,
) -> GraphState {
    for (index, step) in plan.steps.iter().enumerate() {
        if let Some(debug) = &host.shared.debug {
            if let Some(reason) = state.blocked(index, host) {
                state.skip(index, reason);
                state.done_with(index);
                continue;
            }
            let at = Reached {
                frames: &host.frames,
                around: &host.around,
                node: &step.node,
                when: BreakWhen::Before,
                error: None,
                rejects: false,
            };
            let waited = debug.reach(&at, &host.shared.cancel, || frame_values(&state));
            host.shared.add_pause(waited);
            *host.current.borrow_mut() = Some(step.node.clone());
            // A pause inside the subgraphs this node runs shows this graph as
            // it is now.
            if !step.bodies.is_empty() {
                *host.here.borrow_mut() = Some(Arc::new(frame_values(&state)));
            }
        }
        // Cancelled while paused: the node does not run.
        if let Some(invocation) = state.prepare(index, host, began) {
            if invocation.inputs.is_ok() {
                nodes.ran(index);
            }
            let finished = invoke(plan, &mut nodes.objects[index], invocation, host);
            state.store(finished, host);
        }
        observe(&mut state, index, observer);
        state.done_with(index);
        if let Some(debug) = &host.shared.debug {
            let report = state.reports[index].as_ref();
            let ok = report.is_some_and(|report| report.status == NodeStatus::Ok);
            let error = report.and_then(|report| report.error.as_ref());
            if ok || error.is_some() {
                let at = Reached {
                    frames: &host.frames,
                    around: &host.around,
                    node: &step.node,
                    when: BreakWhen::After,
                    error,
                    rejects: host.depth == 0 && publishes_false(plan, index, &state),
                };
                let waited = debug.reach(&at, &host.shared.cancel, || frame_values(&state));
                host.shared.add_pause(waited);
                state.cancelled = state.cancelled || host.shared.cancel.is_cancelled();
            }
        }
    }
    state
}

/// Whether the graph publishes a value this step made that is `false`.
fn publishes_false(plan: &Plan, index: usize, state: &GraphState) -> bool {
    plan.outputs.iter().any(|published| {
        published.step == index
            && matches!(
                state.values.slots.get(published.slot),
                Some(Some(Value::Bool(false)))
            )
    })
}

/// The values of a graph that is executing: outputs of its nodes that have
/// run, in run order, its variables that hold a value, and its inputs.
fn frame_values(state: &GraphState) -> FrameValues {
    let plan = &state.values.plan;
    let mut outputs = Vec::new();
    for (step, report) in plan.steps.iter().zip(&state.reports) {
        if !matches!(report, Some(report) if report.status == NodeStatus::Ok) {
            continue;
        }
        for output in &step.outputs {
            if let Some(value) = state.values.slots.get(output.slot).cloned().flatten() {
                outputs.push((step.node.clone(), output.port.clone(), value));
            }
        }
    }
    let variables = plan
        .variables
        .iter()
        .zip(&state.values.variable_values)
        .filter_map(|(decl, value)| match value {
            Some(Ok(value)) => Some((decl.id.clone(), value.clone())),
            _ => None,
        })
        .collect();
    let inputs = (plan.inputs.iter())
        .zip(&state.values.inputs)
        .filter_map(|(input, value)| Some((input.id.clone(), value.clone()?)))
        .collect();
    FrameValues {
        outputs,
        variables,
        inputs,
    }
}

/// How urgent each step is, when running several at a time can save more than
/// it costs: the time from its start to the end of the run along the longest
/// way that starts with it, by what the steps took before.
fn worth_sharing(plan: &Plan, state: &GraphState, host: &Host) -> Option<Vec<u64>> {
    let shared = &host.shared;
    if !plan.branches || shared.threads <= 1 || shared.debug.is_some() || !state.usable {
        return None;
    }
    let mut unknown = false;
    let mut sum = 0u64;
    let mut ranks = vec![0u64; plan.steps.len()];
    for index in (0..plan.steps.len()).rev() {
        let wanted = state.wanted.as_ref().is_none_or(|wanted| wanted[index]);
        let cost = match plan.costs[index].load(Ordering::Relaxed) {
            _ if !wanted => 0,
            0 => {
                unknown = true;
                WORTH_A_THREAD
            }
            known => known,
        };
        sum = sum.saturating_add(cost);
        let after = plan.steps[index]
            .dependents
            .iter()
            .map(|next| ranks[*next])
            .max()
            .unwrap_or(0);
        ranks[index] = cost.saturating_add(after);
    }
    let longest = ranks.iter().copied().max().unwrap_or(0);
    // A subgraph that never ran is run in turn once, to learn what it takes.
    if unknown {
        return (host.depth == 0).then_some(ranks);
    }
    (sum - longest >= 2 * WORTH_A_THREAD).then_some(ranks)
}

/// Holds the place of a node a thread is running.
struct AtWork;

impl Node for AtWork {
    fn execute(&mut self, _ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        Err(NodeError::internal("the node is running on another thread"))
    }
}

/// What the threads of one graph share.
struct Board {
    plan: Arc<Plan>,
    shared: Arc<Shared>,
    depth: usize,
    place: String,
    began: Duration,
    ranks: Vec<u64>,
    work: Mutex<Work>,
    wake: Condvar,
}

struct Work {
    state: GraphState,
    /// The nodes that are not at work; a step that runs has its own.
    nodes: Nodes,
    /// How many steps each one still waits for.
    waits: Vec<usize>,
    /// Ready steps, the most urgent one last.
    ready: BTreeSet<(u64, std::cmp::Reverse<usize>)>,
    /// Steps that are neither stored nor skipped.
    left: usize,
    /// Steps stored and not yet shown to the observer.
    unseen: Vec<usize>,
    /// The calling thread waits for something to do.
    idle: bool,
    /// A thread ended without doing its part: a defect of the engine or a
    /// panic in a conversion, raised again on the calling thread.
    lost: Option<Box<dyn std::any::Any + Send>>,
    files: BTreeSet<std::path::PathBuf>,
}

impl Board {
    fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Work {
    /// `index` is done with: what waited for it alone is ready.
    fn complete(&mut self, plan: &Plan, ranks: &[u64], index: usize) {
        self.left -= 1;
        self.state.done_with(index);
        self.unseen.push(index);
        for next in &plan.steps[index].dependents {
            self.waits[*next] -= 1;
            if self.waits[*next] == 0 {
                self.ready.insert((ranks[*next], std::cmp::Reverse(*next)));
            }
        }
    }

    /// Whether a ready step is worth another thread.
    fn shareable(&self, plan: &Plan) -> bool {
        self.ready.iter().any(|(_, index)| {
            let cost = plan.costs[index.0].load(Ordering::Relaxed);
            cost == 0 || cost >= WORTH_A_THREAD
        })
    }
}

fn in_parallel(
    plan: &Arc<Plan>,
    nodes: &mut Nodes,
    state: GraphState,
    host: &Host,
    observer: &mut dyn RunObserver,
    began: Duration,
    ranks: Vec<u64>,
) -> GraphState {
    let waits: Vec<usize> = plan.steps.iter().map(|step| step.waits.len()).collect();
    let ready = waits
        .iter()
        .enumerate()
        .filter(|(_, waits)| **waits == 0)
        .map(|(index, _)| (ranks[index], std::cmp::Reverse(index)))
        .collect();
    let board = Arc::new(Board {
        plan: Arc::clone(plan),
        shared: Arc::clone(&host.shared),
        depth: host.depth,
        place: host.place.clone(),
        began,
        ranks,
        work: Mutex::new(Work {
            state,
            nodes: std::mem::take(nodes),
            waits,
            ready,
            left: plan.steps.len(),
            unseen: Vec::new(),
            idle: false,
            lost: None,
            files: BTreeSet::new(),
        }),
        wake: Condvar::new(),
    });
    take_part(&board, host, Some(observer));
    let mut work = board.lock();
    *nodes = std::mem::take(&mut work.nodes);
    host.named(std::mem::take(&mut work.files));
    let empty = Prepared {
        inputs: Vec::new(),
        input_keys: Vec::new(),
        variables: Vec::new(),
        usable: true,
        wanted: None,
        known: None,
        keeps: false,
    };
    std::mem::replace(&mut work.state, GraphState::new(plan, empty, false))
}

/// Asks another thread to take part, if the process has one free.
fn invite(board: &Arc<Board>) {
    let Some(helper) = board.shared.helper() else {
        return;
    };
    let board = Arc::clone(board);
    helper.run(move || {
        let host = Host::new(Arc::clone(&board.shared), board.depth, board.place.clone());
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| take_part(&board, &host, None))) {
            board.lock().lost = Some(panic);
            board.wake.notify_all();
        }
    });
}

/// Takes steps from the board until there are none. The calling thread
/// (with the observer) stays until every step is done; a helper leaves when
/// nothing is ready.
fn take_part(board: &Arc<Board>, host: &Host, mut observer: Option<&mut dyn RunObserver>) {
    let plan = &board.plan;
    let mut work = board.lock();
    loop {
        if observer.is_some() {
            if let Some(panic) = work.lost.take() {
                drop(work);
                std::panic::resume_unwind(panic);
            }
        }
        if let Some(observer) = observer.as_deref_mut() {
            for index in std::mem::take(&mut work.unseen) {
                observe(&mut work.state, index, observer);
            }
        }
        if let Some((_, std::cmp::Reverse(index))) = work.ready.pop_last() {
            let Some(invocation) = work.state.prepare(index, host, board.began) else {
                work.complete(plan, &board.ranks, index);
                continue;
            };
            let at_work: Box<dyn Node> = Box::new(AtWork);
            let mut node = std::mem::replace(&mut work.nodes.objects[index], at_work);
            if invocation.inputs.is_ok() {
                work.nodes.ran(index);
            }
            if work.shareable(plan) {
                if work.idle {
                    board.wake.notify_all();
                    drop(work);
                } else {
                    drop(work);
                    invite(board);
                }
            } else {
                drop(work);
            }
            let finished = invoke(plan, &mut node, invocation, host);
            let files = host.take_files();
            work = board.lock();
            work.nodes.objects[index] = node;
            work.files.extend(files);
            work.state.store(finished, host);
            work.complete(plan, &board.ranks, index);
            if work.left == 0 {
                board.wake.notify_all();
            }
            continue;
        }
        if work.left == 0 || observer.is_none() {
            if work.left == 0 {
                board.wake.notify_all();
            }
            return;
        }
        work.idle = true;
        work = board
            .wake
            .wait(work)
            .unwrap_or_else(PoisonError::into_inner);
        work.idle = false;
    }
}
