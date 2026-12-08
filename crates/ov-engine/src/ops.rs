//! The structured operations of the engine: nodes that run subgraphs.
//!
//! An operation is an ordinary [`Node`] to the executor that runs it. What
//! makes it structured is that it owns one executor per subgraph it can run
//! and decides when that executor runs. The executors are created with the
//! node, so every place a subgraph is used has its own node objects and
//! their state.

use std::sync::Arc;

use ov_core::{
    ErrorFrame, ExecContext, InterfaceId, Node, NodeError, NodeFactory, PortId, SubgraphId, Value,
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
        let report = self
            .executor
            .run_nested(inputs, host, ctx.cancellation(), ctx.base_dir());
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
        host.nested.borrow_mut().push(NestedRun {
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
