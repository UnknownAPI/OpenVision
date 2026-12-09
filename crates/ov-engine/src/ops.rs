//! The structured operations of the engine: nodes that run subgraphs.
//!
//! An operation is an ordinary [`Node`] to the executor that runs it. What
//! makes it structured is that it owns one executor per subgraph it can run
//! and decides when that executor runs. The executors are created with the
//! node, so every place a subgraph is used has its own node objects and
//! their state.

use std::sync::Arc;

use ov_core::{
    ErrorFrame, ExecContext, InterfaceId, Node, NodeError, NodeFactory, PortId, SubgraphId, Type,
    Value,
};

use crate::compile::Plan;
use crate::execute::{Executor, Host, NestedRun, NodeStatus, RunStatus, Validity};

/// One subgraph an operation can run, with the node objects of this place.
pub(crate) struct Body {
    subgraph: SubgraphId,
    executor: Executor,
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
        })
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
    /// returns its outputs. A failure inside is returned as the failure of
    /// the calling node, with the place it happened added to its path.
    pub fn run(
        &mut self,
        inputs: &[(PortId, Value)],
        label: Option<&str>,
        iteration: Option<u64>,
        ctx: &ExecContext<'_>,
    ) -> Result<Vec<(InterfaceId, Value)>, NodeError> {
        let host = ctx.host::<Host>().ok_or_else(|| {
            NodeError::internal("a structured operation can only run inside the engine")
        })?;
        let limit = host.shared.budget.max_call_depth;
        if host.depth >= limit {
            return Err(NodeError::budget(format!(
                "subgraphs are nested more than {limit} levels deep"
            )));
        }
        let report = self.executor.run_nested(
            inputs,
            host,
            (&self.subgraph, label, iteration),
            ctx.cancellation(),
            ctx.base_dir(),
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
        host.record(NestedRun {
            subgraph: self.subgraph.clone(),
            label: label.map(str::to_owned),
            iteration,
            status: report.status,
            duration: report.total_duration,
            nodes: report.nodes,
        });
        if let Some(error) = failure {
            return Err(error);
        }
        if let Some(reason) = unusable {
            return Err(NodeError::internal(format!(
                "subgraph `{}` completed without a usable result: {reason}",
                self.subgraph
            )));
        }
        Ok(outputs)
    }
}

/// `call`: runs one subgraph once; ports are the subgraph's interface.
struct Call {
    body: Body,
}

impl Node for Call {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let outputs = self.body.run(ctx.inputs(), None, None, ctx)?;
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
        let outputs = body.run(ctx.inputs(), Some(label.as_str()), None, ctx)?;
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
}

/// `for_each` and `repeat`: runs the body once per iteration, in order, on
/// the calling thread. Every iteration is charged to the run's budget and
/// checks for cancellation, so a loop over an empty body is bounded too.
struct Loop {
    spec: Arc<LoopSpec>,
    body: Body,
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
        let host = ctx.host::<Host>().ok_or_else(|| {
            NodeError::internal("a structured operation can only run inside the engine")
        })?;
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
        let mut passed: Vec<(PortId, Value)> = ctx
            .inputs()
            .iter()
            .filter(|(port, _)| port.as_str() != own)
            .cloned()
            .collect();
        let mut collected: Vec<Vec<Value>> = spec.collected.iter().map(|_| Vec::new()).collect();
        let mut kept: Vec<Value> = Vec::new();
        let mut stopped = spec.stop.is_none();

        for iteration in 0..planned {
            if ctx.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            host.shared.charge_iteration()?;
            let mut inputs = passed.clone();
            let item = items
                .as_ref()
                .and_then(|items| items.get(usize::try_from(iteration).ok()?));
            if let (Some((port, _)), Some(item)) = (&spec.item, item) {
                inputs.push((port.clone(), item.clone()));
            }
            if let Some(port) = &spec.index {
                let index = i64::try_from(iteration).unwrap_or(i64::MAX);
                inputs.push((port.clone(), Value::Int(index)));
            }
            let outputs = self.body.run(&inputs, None, Some(iteration), ctx)?;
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
                    if let Some(entry) = passed
                        .iter_mut()
                        .find(|(port, _)| port.as_str() == id.as_str())
                    {
                        entry.1 = value;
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
            let value = passed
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
    }

    fn end_run(&mut self) -> Result<(), NodeError> {
        self.body.finish()
    }
}

struct LoopFactory {
    spec: Arc<LoopSpec>,
    subgraph: SubgraphId,
    plan: Arc<Plan>,
}

impl NodeFactory for LoopFactory {
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        Ok(Box::new(Loop {
            spec: Arc::clone(&self.spec),
            body: Body::new(&self.subgraph, &self.plan)?,
        }))
    }
}

pub(crate) fn looped(
    spec: LoopSpec,
    subgraph: SubgraphId,
    plan: Arc<Plan>,
) -> Arc<dyn NodeFactory> {
    Arc::new(LoopFactory {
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
        let host = ctx.host::<Host>().ok_or_else(|| {
            NodeError::internal("a structured operation can only run inside the engine")
        })?;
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
            match self.body.run(ctx.inputs(), Some("body"), numbered, ctx) {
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
        let outputs = fallback.run(&inputs, Some("fallback"), None, ctx)?;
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
