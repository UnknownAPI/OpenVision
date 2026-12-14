//! The structured operations of the engine: nodes that run subgraphs.
//!
//! An operation is an ordinary [`Node`] to the executor that runs it. What
//! makes it structured is that it owns one executor per subgraph it can run
//! and decides when that executor runs. The executors are created with the
//! node, so every place a subgraph is used has its own node objects and
//! their state.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ov_core::{
    ContentKey, ErrorFrame, ExecContext, InterfaceId, KeyBuilder, Node, NodeError, NodeFactory,
    NodeId, PortId, SubgraphId, Type, Value, content_key,
};

use crate::compile::Plan;
use crate::execute::{
    Executor, Host, NestedRun, NodeStatus, Repeated, RunStatus, Shared, TraceLevel, Validity,
};
use crate::schedule::WORTH_A_THREAD;

/// One subgraph an operation can run, with the node objects of this place.
pub(crate) struct Body {
    subgraph: SubgraphId,
    executor: Executor,
    /// What its runs have in common, in a loop.
    repeated: Repeated,
}

impl Body {
    pub fn new(subgraph: &SubgraphId, plan: &Arc<Plan>) -> Result<Self, NodeError> {
        let executor = Executor::new(Arc::clone(plan)).map_err(|error| {
            NodeError::new(
                error.error.kind,
                format!("in subgraph `{subgraph}`: {error}"),
            )
        })?;
        Ok(Self {
            subgraph: subgraph.clone(),
            executor,
            repeated: Repeated::default(),
        })
    }

    /// The same subgraph with node objects of its own.
    fn another(&self) -> Result<Self, NodeError> {
        Self::new(&self.subgraph, self.executor.shared_plan())
    }

    pub fn reset(&mut self) {
        self.executor.reset();
    }

    /// Ends the run for the nodes of the subgraph that executed in it. The
    /// first failure is reported with the node it came from.
    pub fn finish(&mut self) -> Result<(), NodeError> {
        match self.executor.finish().into_iter().next() {
            Some((node, error)) => {
                let mut wrapped = NodeError::new(
                    error.kind,
                    format!("{}/{node}: {}", self.subgraph, error.message),
                );
                wrapped.code = error.code;
                Err(wrapped)
            }
            None => Ok(()),
        }
    }

    /// Runs the subgraph once with `inputs` (by interface identifier) and
    /// returns its outputs. `keys` say how the first of them are recognised.
    /// A failure inside is returned as the failure of the calling node, with
    /// the place it happened added to its path.
    pub fn run(
        &mut self,
        inputs: &[(PortId, Value)],
        keys: &[Option<ContentKey>],
        label: Option<&str>,
        iteration: Option<u64>,
        host: &Host,
    ) -> Outputs {
        let (run, outputs) = self.run_apart(inputs, keys, label, iteration, host);
        if let Some(run) = run {
            host.record(run);
        }
        outputs
    }

    /// Like [`Body::run`], without keeping the report.
    fn run_apart(
        &mut self,
        inputs: &[(PortId, Value)],
        keys: &[Option<ContentKey>],
        label: Option<&str>,
        iteration: Option<u64>,
        host: &Host,
    ) -> (Option<NestedRun>, Outputs) {
        let limit = host.shared.budget.max_call_depth;
        if host.depth >= limit {
            let error = NodeError::budget(format!(
                "subgraphs are nested more than {limit} levels deep"
            ));
            return (None, Err(error));
        }
        let started = host.shared.elapsed();
        let report = self.executor.run_nested(
            inputs,
            keys,
            host,
            (&self.subgraph, label, iteration),
            &mut self.repeated,
        );
        let failure = match report.status {
            RunStatus::Completed => None,
            RunStatus::Cancelled => Some(NodeError::cancelled()),
            RunStatus::Failed => Some(
                report
                    .nodes
                    .iter()
                    .find(|node| node.status == NodeStatus::Failed)
                    .and_then(|node| Some((node, node.error.clone()?)))
                    .map(|(node, error)| {
                        error.nested_in(ErrorFrame {
                            subgraph: self.subgraph.clone(),
                            iteration,
                            node: node.node.clone(),
                        })
                    })
                    .unwrap_or_else(|| {
                        NodeError::internal(format!(
                            "subgraph `{}` failed without a failed node",
                            self.subgraph
                        ))
                    }),
            ),
        };
        let mut outputs = Vec::with_capacity(report.outputs.len());
        let mut unusable = None;
        for (id, published) in report.outputs {
            match (published.value, published.validity) {
                (Some(value), Validity::Valid) => outputs.push((id, value)),
                (_, Validity::Invalid { reason }) => {
                    unusable.get_or_insert(format!("output `{id}`: {reason}"));
                }
                (None, Validity::Valid) => {
                    unusable.get_or_insert(format!("output `{id}` has no value"));
                }
            }
        }
        let run = NestedRun {
            subgraph: self.subgraph.clone(),
            label: label.map(str::to_owned),
            iteration,
            status: report.status,
            started,
            duration: report.total_duration,
            nodes: report.nodes,
        };
        let outputs = match (failure, unusable) {
            (Some(error), _) => Err(error),
            (None, Some(reason)) => Err(NodeError::internal(format!(
                "subgraph `{}` completed without a usable result: {reason}",
                self.subgraph
            ))),
            (None, None) => Ok(outputs),
        };
        (Some(run), outputs)
    }
}

type Outputs = Result<Vec<(InterfaceId, Value)>, NodeError>;

/// The engine's side of the node execution `ctx` belongs to.
fn host_of<'a>(ctx: &ExecContext<'a>) -> Result<&'a Host, NodeError> {
    ctx.host::<Host>()
        .ok_or_else(|| NodeError::internal("a structured operation can only run inside the engine"))
}

/// `call`: runs one subgraph once; ports are the subgraph's interface.
struct Call {
    body: Body,
}

impl Node for Call {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let host = host_of(ctx)?;
        let keys = host.input_keys.take();
        let outputs = self.body.run(ctx.inputs(), &keys, None, None, host)?;
        for (id, value) in outputs {
            ctx.set_output(id.as_str(), value)?;
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.body.reset();
    }

    fn end_run(&mut self) -> Result<(), NodeError> {
        self.body.finish()
    }
}

struct CallFactory {
    subgraph: SubgraphId,
    plan: Arc<Plan>,
}

impl NodeFactory for CallFactory {
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        Ok(Box::new(Call {
            body: Body::new(&self.subgraph, &self.plan)?,
        }))
    }
}

pub(crate) fn call(subgraph: SubgraphId, plan: Arc<Plan>) -> Arc<dyn NodeFactory> {
    Arc::new(CallFactory { subgraph, plan })
}

/// One alternative of a node that runs exactly one of several subgraphs.
pub(crate) struct Arm {
    /// The selector value that chooses this alternative; `None` is chosen
    /// when no other alternative is.
    pub when: Option<Value>,
    /// Shown in reports: `then`, `else`, `case …`, `default`.
    pub label: String,
    /// What runs. `None`: nothing runs and the node has no outputs.
    pub body: Option<(SubgraphId, Arc<Plan>)>,
}

/// `if` and `match`: runs the first alternative whose value equals the
/// selector input. The other alternatives are not touched in any way: their
/// nodes do not execute, so they can neither fail nor have effects.
struct Branch {
    selector: PortId,
    arms: Vec<(Option<Value>, String, Option<Body>)>,
}

impl Node for Branch {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let selected = ctx.input_value(self.selector.as_str())?.clone();
        let chosen = self
            .arms
            .iter_mut()
            .find(|(when, _, _)| match when {
                Some(value) => value.try_eq(&selected) == Some(true),
                None => true,
            })
            .ok_or_else(|| {
                NodeError::invalid_input(format!("no case matches {}", show(&selected)))
            })?;
        let (_, label, body) = chosen;
        let Some(body) = body else {
            return Ok(());
        };
        let host = host_of(ctx)?;
        let keys = host.input_keys.take();
        let outputs = body.run(ctx.inputs(), &keys, Some(label.as_str()), None, host)?;
        for (id, value) in outputs {
            ctx.set_output(id.as_str(), value)?;
        }
        Ok(())
    }

    fn reset(&mut self) {
        for (_, _, body) in &mut self.arms {
            if let Some(body) = body {
                body.reset();
            }
        }
    }

    fn end_run(&mut self) -> Result<(), NodeError> {
        // Every alternative is told, also after one of them failed.
        let mut first = Ok(());
        for (_, _, body) in &mut self.arms {
            if let Some(body) = body {
                let result = body.finish();
                if first.is_ok() {
                    first = result;
                }
            }
        }
        first
    }
}

struct BranchFactory {
    selector: PortId,
    arms: Vec<Arm>,
}

impl NodeFactory for BranchFactory {
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        let arms = self
            .arms
            .iter()
            .map(|arm| {
                let body = match &arm.body {
                    Some((subgraph, plan)) => Some(Body::new(subgraph, plan)?),
                    None => None,
                };
                Ok((arm.when.clone(), arm.label.clone(), body))
            })
            .collect::<Result<_, NodeError>>()?;
        Ok(Box::new(Branch {
            selector: self.selector.clone(),
            arms,
        }))
    }
}

/// `arms` are tried in order; one without a value must come last.
pub(crate) fn branch(selector: PortId, arms: Vec<Arm>) -> Arc<dyn NodeFactory> {
    Arc::new(BranchFactory { selector, arms })
}

/// A selector value as it is named in messages and reports.
pub(crate) fn show(value: &Value) -> String {
    match value {
        Value::Bool(value) => value.to_string(),
        Value::Int(value) => value.to_string(),
        Value::String(value) => value.to_string(),
        Value::Enum(value) => value.variant().to_string(),
        other => format!("a value of `{}`", other.value_type()),
    }
}

/// What a loop node needs to know about its body at run time.
pub(crate) struct LoopSpec {
    /// `for_each`: the body input that receives the item, and its type.
    pub item: Option<(PortId, Type)>,
    /// The body input that receives the number of the iteration.
    pub index: Option<PortId>,
    /// Outputs of the body that become its inputs of the same name in the
    /// next iteration.
    pub carry: Vec<InterfaceId>,
    /// `for_each`: the boolean output that selects the items of `kept`.
    pub keep: Option<InterfaceId>,
    /// `repeat`: the boolean output that ends the loop.
    pub stop: Option<InterfaceId>,
    /// Outputs gathered into one list per run, with their element types.
    pub collected: Vec<(InterfaceId, Type)>,
    pub max_iterations: u64,
    /// No iteration can see another one: nothing is carried, nothing stops
    /// the loop early, and the body has neither effects nor state.
    pub apart: bool,
}

/// `for_each` and `repeat`: runs the body once per iteration. Every iteration
/// is charged to the run's budget and checks for cancellation, so a loop over
/// an empty body is bounded too.
///
/// Iterations that cannot see each other may run at the same time, each
/// thread with node objects of its own. The result and the report are those of
/// running them in order: results are joined by iteration, and when one fails
/// it is the first that counts.
struct Loop {
    spec: Arc<LoopSpec>,
    body: Body,
    /// More bodies, for the threads that took part in an earlier run.
    others: Vec<Body>,
    /// The steps of the body that give the same in every iteration.
    invariant: Option<Arc<Vec<bool>>>,
}

/// What one run of a loop goes through.
struct Passes {
    items: Option<Vec<Value>>,
    list_key: Option<ContentKey>,
    /// Everything the body reads that is not the item or the index.
    passed: Vec<(PortId, Value)>,
    keys: Vec<Option<ContentKey>>,
}

impl Passes {
    fn item(&self, iteration: u64) -> Option<&Value> {
        self.items.as_ref()?.get(usize::try_from(iteration).ok()?)
    }

    fn run(
        &self,
        spec: &LoopSpec,
        body: &mut Body,
        iteration: u64,
        host: &Host,
    ) -> (Option<NestedRun>, Outputs) {
        let mut inputs = self.passed.clone();
        let mut keys = self.keys.clone();
        if let (Some((port, _)), Some(item)) = (&spec.item, self.item(iteration)) {
            inputs.push((port.clone(), item.clone()));
            if host.shared.cache.is_some() {
                keys.resize(inputs.len() - 1, None);
                keys.push(self.key_of_item(iteration, item));
            }
        }
        if let Some(port) = &spec.index {
            let index = i64::try_from(iteration).unwrap_or(i64::MAX);
            inputs.push((port.clone(), Value::Int(index)));
        }
        body.run_apart(&inputs, &keys, None, Some(iteration), host)
    }

    /// Small items are known by what they are: of a list that changed, those
    /// that did not are still recognised. Pixels are known by the list.
    fn key_of_item(&self, iteration: u64, item: &Value) -> Option<ContentKey> {
        match item {
            Value::Image(_) | Value::Tensor(_) | Value::List(_) => None,
            other => content_key(other),
        }
        .or_else(|| {
            let mut builder = KeyBuilder::new("item");
            builder.key(self.list_key.as_ref()?).number(iteration);
            Some(builder.finish())
        })
    }
}

/// The iterations of one loop that several threads work on.
struct Race {
    spec: Arc<LoopSpec>,
    passes: Passes,
    shared: Arc<Shared>,
    depth: usize,
    place: String,
    /// The loop itself.
    node: Option<NodeId>,
    planned: u64,
    /// How many iterations a thread takes at once.
    chunk: u64,
    next: AtomicU64,
    /// The first iteration known to have failed.
    failed: AtomicU64,
    finish: Mutex<Finish>,
    wake: Condvar,
}

/// The result of one iteration; the report only if it may be kept.
struct Lap {
    iteration: u64,
    run: Option<NestedRun>,
    outputs: Outputs,
}

#[derive(Default)]
struct Finish {
    laps: Vec<Lap>,
    files: BTreeSet<PathBuf>,
    bodies: Vec<Body>,
    /// Threads that are still at work.
    running: usize,
    /// A thread ended without doing its part: a defect of the engine.
    lost: bool,
}

impl Race {
    fn lock(&self) -> MutexGuard<'_, Finish> {
        self.finish.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes iterations until there are none left that matter.
    fn take_part(&self, body: &mut Body) {
        let host = Host::new(Arc::clone(&self.shared), self.depth, self.place.clone());
        host.current.replace(self.node.clone());
        let trace = &self.shared.trace;
        let mut laps = Vec::new();
        'all: loop {
            let first = self.next.fetch_add(self.chunk, Ordering::Relaxed);
            for iteration in first..first.saturating_add(self.chunk).min(self.planned) {
                // What comes after a failure does not count.
                if iteration > self.failed.load(Ordering::Relaxed) {
                    break 'all;
                }
                let charged = if self.shared.cancel.is_cancelled() {
                    Err(NodeError::cancelled())
                } else {
                    self.shared.charge_iteration()
                };
                let (run, outputs) = match charged {
                    Ok(()) => self.passes.run(&self.spec, body, iteration, &host),
                    Err(error) => (None, Err(error)),
                };
                if outputs.is_err() {
                    self.failed.fetch_min(iteration, Ordering::Relaxed);
                }
                // A report that is one too many is not held until the end.
                let run = run.filter(|run| {
                    run.status != RunStatus::Completed
                        || (trace.level != TraceLevel::Minimal
                            && iteration < trace.max_iterations_per_node as u64)
                });
                laps.push(Lap {
                    iteration,
                    run,
                    outputs,
                });
            }
            if first.saturating_add(self.chunk) >= self.planned {
                break;
            }
        }
        let mut finish = self.lock();
        finish.laps.append(&mut laps);
        finish.files.extend(host.take_files());
    }
}

/// Says that a thread is done, however it ended.
struct Leaving {
    race: Arc<Race>,
    body: Option<Body>,
}

impl Drop for Leaving {
    fn drop(&mut self) {
        let mut finish = self.race.lock();
        finish.running -= 1;
        finish.lost |= std::thread::panicking();
        finish.bodies.extend(self.body.take());
        drop(finish);
        self.race.wake.notify_all();
    }
}

impl Loop {
    /// Runs the iterations from `first` on several threads and returns what
    /// they gave, in order, up to and with the first that failed.
    fn race(
        &mut self,
        passes: Passes,
        first: u64,
        planned: u64,
        each: Duration,
        host: &Host,
    ) -> (Passes, Vec<Lap>) {
        let each = crate::execute::nanos(each).max(1);
        let left = planned - first;
        // Enough work at once that taking it costs little beside, and enough
        // pieces that the threads end at about the same time.
        let chunk = (WORTH_A_THREAD / each).clamp(1, (left / 8).max(1));
        let began = Instant::now();
        let race = Arc::new(Race {
            spec: Arc::clone(&self.spec),
            passes,
            shared: Arc::clone(&host.shared),
            depth: host.depth,
            place: host.place.clone(),
            node: host.current.borrow().clone(),
            planned,
            chunk,
            next: AtomicU64::new(first),
            failed: AtomicU64::new(u64::MAX),
            finish: Mutex::default(),
            wake: Condvar::new(),
        });
        for _ in 1..left.div_ceil(chunk) {
            let Some(helper) = host.shared.helper() else {
                break;
            };
            let body = match self.others.pop() {
                Some(body) => body,
                None => match self.body.another() {
                    Ok(body) => body,
                    // The threads there are do the work.
                    Err(_) => break,
                },
            };
            let mut body = body;
            body.repeated = self.body.repeated.clone();
            race.lock().running += 1;
            let mut leaving = Leaving {
                race: Arc::clone(&race),
                body: Some(body),
            };
            helper.run(move || {
                let race = Arc::clone(&leaving.race);
                if let Some(body) = &mut leaving.body {
                    race.take_part(body);
                }
            });
        }
        race.take_part(&mut self.body);
        let mut finish = race.lock();
        while finish.running > 0 {
            finish = race
                .wake
                .wait(finish)
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.others.append(&mut finish.bodies);
        host.named(std::mem::take(&mut finish.files));
        let mut laps = std::mem::take(&mut finish.laps);
        if finish.lost {
            laps.push(Lap {
                iteration: first,
                run: None,
                outputs: Err(NodeError::internal("a thread of the loop was lost")),
            });
        }
        drop(finish);
        laps.sort_by_key(|lap| lap.iteration);
        if let Some(failed) = laps.iter().position(|lap| lap.outputs.is_err()) {
            laps.truncate(failed + 1);
        }
        host.spend(began.elapsed());
        let passes = Passes {
            items: race.passes.items.clone(),
            list_key: race.passes.list_key,
            passed: race.passes.passed.clone(),
            keys: Vec::new(),
        };
        (passes, laps)
    }
}

fn flag(outputs: &[(InterfaceId, Value)], name: &InterfaceId) -> Result<bool, NodeError> {
    match outputs.iter().find(|(id, _)| id == name) {
        Some((_, Value::Bool(value))) => Ok(*value),
        _ => Err(NodeError::internal(format!(
            "the body did not produce the boolean `{name}`"
        ))),
    }
}

impl Node for Loop {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let spec = Arc::clone(&self.spec);
        let host = host_of(ctx)?;
        let keys = host.input_keys.take();
        let limit = spec.max_iterations;

        // What the loop goes through: the items of a list, or a count.
        let items: Option<Vec<Value>> = match &spec.item {
            Some(_) => match ctx.input_value("items")? {
                Value::List(list) => {
                    host.shared.check_collection(list.len(), "input `items`")?;
                    Some(list.items().to_vec())
                }
                other => {
                    return Err(NodeError::internal(format!(
                        "`items` is `{}`, not a list",
                        other.value_type()
                    )));
                }
            },
            None => None,
        };
        let planned: u64 = match (&items, &spec.stop) {
            (Some(items), _) => items.len() as u64,
            (None, Some(_)) => limit,
            (None, None) => {
                let count: i64 = ctx.input("count")?;
                u64::try_from(count).map_err(|_| {
                    NodeError::invalid_input(format!("`count` is {count}; it cannot be negative"))
                })?
            }
        };
        if planned > limit {
            let what = if items.is_some() {
                "items"
            } else {
                "iterations"
            };
            return Err(NodeError::budget(format!(
                "{planned} {what} were asked for; this loop is limited to {limit}"
            )));
        }

        // Everything the body reads that is not the item or the index.
        // Carried values are replaced after every iteration.
        let own = match (&spec.item, &spec.stop) {
            (Some(_), _) => "items",
            (None, None) => "count",
            // A loop that runs until the body stops it has no input of its own.
            (None, Some(_)) => "",
        };
        let mut passes = Passes {
            items,
            list_key: None,
            passed: Vec::with_capacity(ctx.inputs().len()),
            keys: Vec::with_capacity(keys.len()),
        };
        for (at, (port, value)) in ctx.inputs().iter().enumerate() {
            let key = keys.get(at).copied().flatten();
            if port.as_str() == own {
                passes.list_key = key;
            } else {
                passes.passed.push((port.clone(), value.clone()));
                passes.keys.push(key);
            }
        }
        let mut collected: Vec<Vec<Value>> = spec.collected.iter().map(|_| Vec::new()).collect();
        let mut kept: Vec<Value> = Vec::new();
        let mut stopped = spec.stop.is_none();

        // A debugged run shows every step of every iteration.
        self.body.repeated = Repeated {
            steps: (host.shared.debug.is_none() && planned > 1)
                .then(|| self.invariant.clone())
                .flatten(),
            known: None,
        };
        // Iterations that were run apart, waiting to be joined.
        let mut laps = Vec::new().into_iter();
        let mut iteration = 0;
        while iteration < planned {
            let lap = match laps.next() {
                Some(lap) => {
                    let Lap { run, outputs, .. } = lap;
                    match run {
                        Some(run) => host.keep(run),
                        None if outputs.is_ok() => host.omit(),
                        None => {}
                    }
                    outputs
                }
                None => {
                    if ctx.is_cancelled() {
                        return Err(NodeError::cancelled());
                    }
                    host.shared.charge_iteration()?;
                    let (run, outputs) = passes.run(&spec, &mut self.body, iteration, host);
                    let each = run.as_ref().map_or(Duration::ZERO, |run| run.duration);
                    if let Some(run) = run {
                        host.record(run);
                    }
                    // One iteration told what they take.
                    let left = planned - iteration - 1;
                    let worth = crate::execute::nanos(each).saturating_mul(left);
                    if spec.apart
                        && outputs.is_ok()
                        && left > 1
                        && host.shared.may_race()
                        && worth >= 2 * WORTH_A_THREAD
                    {
                        let (back, done) = self.race(passes, iteration + 1, planned, each, host);
                        passes = back;
                        laps = done.into_iter();
                    }
                    outputs
                }
            };
            let outputs = lap?;
            let item = passes.item(iteration);
            if let (Some(name), Some(item)) = (&spec.keep, item) {
                if flag(&outputs, name)? {
                    kept.push(item.clone());
                }
            }
            let stop = match &spec.stop {
                Some(name) => flag(&outputs, name)?,
                None => false,
            };
            for (id, value) in outputs {
                if spec.carry.contains(&id) {
                    let at =
                        (passes.passed.iter()).position(|(port, _)| port.as_str() == id.as_str());
                    if let Some(at) = at {
                        passes.passed[at].1 = value;
                        // From now on known by what it is.
                        if let Some(key) = passes.keys.get_mut(at) {
                            *key = None;
                        }
                    }
                } else if let Some(position) =
                    spec.collected.iter().position(|(name, _)| *name == id)
                {
                    collected[position].push(value);
                }
            }
            if stop {
                stopped = true;
                break;
            }
            iteration += 1;
        }
        if !stopped {
            return Err(NodeError::budget(format!(
                "the loop did not stop within {limit} iterations"
            )));
        }

        let list = |element: &Type, values: Vec<Value>| {
            Value::list(element.clone(), values)
                .map_err(|error| NodeError::internal(format!("collected values: {error}")))
        };
        for name in &spec.carry {
            let value = passes
                .passed
                .iter()
                .find(|(port, _)| port.as_str() == name.as_str())
                .map(|(_, value)| value.clone())
                .ok_or_else(|| {
                    NodeError::internal(format!("carried value `{name}` has no initial value"))
                })?;
            ctx.set_output(name.as_str(), value)?;
        }
        for ((name, element), values) in spec.collected.iter().zip(collected) {
            ctx.set_output(name.as_str(), list(element, values)?)?;
        }
        if let (Some(_), Some((_, element))) = (&spec.keep, &spec.item) {
            ctx.set_output("kept", list(element, kept)?)?;
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.body.reset();
        for body in &mut self.others {
            body.reset();
        }
    }

    fn end_run(&mut self) -> Result<(), NodeError> {
        // Every body is told, also after one of them failed.
        self.others
            .iter_mut()
            .fold(self.body.finish(), |first, body| {
                let result = body.finish();
                first.and(result)
            })
    }
}

struct LoopFactory {
    invariant: Option<Arc<Vec<bool>>>,
    spec: Arc<LoopSpec>,
    subgraph: SubgraphId,
    plan: Arc<Plan>,
}

impl NodeFactory for LoopFactory {
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        Ok(Box::new(Loop {
            spec: Arc::clone(&self.spec),
            body: Body::new(&self.subgraph, &self.plan)?,
            others: Vec::new(),
            invariant: self.invariant.clone(),
        }))
    }
}

pub(crate) fn looped(
    spec: LoopSpec,
    subgraph: SubgraphId,
    plan: Arc<Plan>,
) -> Arc<dyn NodeFactory> {
    let varying = (spec.item.iter().map(|(port, _)| port.as_str()))
        .chain(spec.index.iter().map(PortId::as_str))
        .chain(spec.carry.iter().map(InterfaceId::as_str))
        .collect();
    let invariant = plan.invariant(&varying);
    Arc::new(LoopFactory {
        invariant: invariant.contains(&true).then(|| Arc::new(invariant)),
        spec: Arc::new(spec),
        subgraph,
        plan,
    })
}

/// `try`: runs the body up to `attempts` times and then the fallback.
///
/// What a failed attempt did is not undone: its effects have happened and
/// the state of its nodes is whatever the failure left.
struct Try {
    body: Body,
    fallback: Option<Body>,
    attempts: u32,
}

impl Node for Try {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let host = host_of(ctx)?;
        let keys = host.input_keys.take();
        let retrying = self.attempts > 1;
        let mut last = None;
        for attempt in 0..u64::from(self.attempts) {
            if ctx.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            if attempt > 0 {
                // A retry repeats work like a loop does and is bounded with it.
                host.shared.charge_iteration()?;
            }
            let numbered = retrying.then_some(attempt);
            match (self.body).run(ctx.inputs(), &keys, Some("body"), numbered, host) {
                Ok(outputs) => {
                    for (id, value) in outputs {
                        ctx.set_output(id.as_str(), value)?;
                    }
                    if self.fallback.is_some() {
                        ctx.set_output("recovered", false)?;
                    }
                    return Ok(());
                }
                Err(error) if error.kind.is_recoverable() => last = Some(error),
                Err(error) => return Err(error),
            }
        }
        let error =
            last.ok_or_else(|| NodeError::internal("a `try` without an attempt has no result"))?;
        let Some(fallback) = &mut self.fallback else {
            return Err(error);
        };
        let described = if error.path.is_empty() {
            error.message.clone()
        } else {
            format!("{}: {}", error.path_text(), error.message)
        };
        let mut inputs = ctx.inputs().to_vec();
        inputs.push((PortId::from_static("error"), Value::from(described)));
        let outputs = fallback.run(&inputs, &keys, Some("fallback"), None, host)?;
        for (id, value) in outputs {
            ctx.set_output(id.as_str(), value)?;
        }
        ctx.set_output("recovered", true)
    }

    fn reset(&mut self) {
        self.body.reset();
        if let Some(fallback) = &mut self.fallback {
            fallback.reset();
        }
    }

    fn end_run(&mut self) -> Result<(), NodeError> {
        let body = self.body.finish();
        let fallback = match &mut self.fallback {
            Some(fallback) => fallback.finish(),
            None => Ok(()),
        };
        body.and(fallback)
    }
}

struct TryFactory {
    body: (SubgraphId, Arc<Plan>),
    fallback: Option<(SubgraphId, Arc<Plan>)>,
    attempts: u32,
}

impl NodeFactory for TryFactory {
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        Ok(Box::new(Try {
            body: Body::new(&self.body.0, &self.body.1)?,
            fallback: match &self.fallback {
                Some((subgraph, plan)) => Some(Body::new(subgraph, plan)?),
                None => None,
            },
            attempts: self.attempts,
        }))
    }
}

pub(crate) fn attempt(
    body: Option<(SubgraphId, Arc<Plan>)>,
    fallback: Option<(SubgraphId, Arc<Plan>)>,
    attempts: u32,
) -> Option<Arc<dyn NodeFactory>> {
    Some(Arc::new(TryFactory {
        body: body?,
        fallback,
        attempts,
    }))
}

/// `set`: passes its input on. The executor stores what the node produced
/// in the variable the step writes, after the value has been checked like
/// every other output.
struct Set;

impl Node for Set {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let value = ctx.input_value("value")?.clone();
        ctx.set_output("value", value)
    }
}

pub(crate) fn set() -> Arc<dyn NodeFactory> {
    Arc::new(|| Ok(Box::new(Set) as Box<dyn Node>))
}
