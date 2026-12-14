//! Validation and lowering of a [`Workflow`] into an executable [`Plan`].
//!
//! `compile` never stops at the first problem: it reports every diagnostic it
//! can find so an editor can show them all at once. A plan is produced only
//! when there are no errors.
//!
//! Generic nodes are specialised here, once per compilation: the type
//! parameters of every node instance are inferred from the types of its
//! sources (see [`infer`]) and the plan records concrete types only.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use ov_core::{
    Capabilities, Compatibility, ContentKey, Conversion, Diagnostic, InputDefinition, InterfaceId,
    KeyBuilder, Literal, NodeDefinition, NodeFactory, NodeId, NodeTypeId, OutputDefinition, PortId,
    RegisteredNode, Registry, SubgraphId, Type, TypeKind, TypeVarId, Value, ValueCheck, VariableId,
    content_key, core_types,
};
use ov_expr::{Checked, Compiled, ErrorKind, Expr, ExprError, Missing, Scope};
use serde::Serialize;

use crate::interface::Interface;
use crate::ops;
use crate::workflow::{
    Binding, BodyChoices, Graph, MatchOperation, NodeInstance, NodeKind, Subgraph, Variable,
    VariableScope, Workflow,
};

/// A validated workflow lowered to a linear, dependency-ordered list of
/// steps. Values travel through numbered slots instead of named connections.
///
/// The plan owns everything execution needs (node factories, conversions,
/// constants, value checks), so an executor does not need the registry or
/// the workflow. It contains no type variables.
pub struct Plan {
    pub(crate) steps: Vec<Step>,
    pub(crate) slot_count: usize,
    pub(crate) inputs: Vec<PlanInput>,
    pub(crate) outputs: Vec<PlanOutput>,
    /// Every declared variable, in identifier order.
    pub(crate) variables: Vec<PlanVariable>,
    /// How values are drawn, for nodes that render overlays.
    pub(crate) overlays: ov_core::OverlayResolver,
    /// How nodes build structures of registered types.
    pub(crate) structures: ov_core::StructureDefaults,
    pub(crate) backends: ov_core::InferenceBackends,
    /// How many need what each step makes: later steps and the observer; more
    /// than there can be for one whose output the graph publishes.
    pub(crate) uses: Vec<usize>,
    /// Whether two steps can ever be ready at the same time.
    pub(crate) branches: bool,
    /// What each step took the last time, in nanoseconds; 0: it never ran.
    /// Shared by every executor of the plan; used to decide what is worth a
    /// thread, never for a result.
    pub(crate) costs: Vec<std::sync::atomic::AtomicU64>,
    /// The extensions and the engine the plan was made with: a result of
    /// another version is another result.
    pub(crate) made_with: Arc<str>,
    identity: OnceLock<ContentKey>,
    most: OnceLock<Most>,
}

/// The most a run of a plan can do: nodes executed and iterations of loops,
/// with those in subgraphs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Most {
    pub operations: u64,
    pub iterations: u64,
}

impl Plan {
    /// Node instances in execution order.
    pub fn order(&self) -> impl Iterator<Item = &NodeId> {
        self.steps.iter().map(|step| &step.node)
    }

    /// The most a run can do, by the bounds the workflow states.
    pub(crate) fn most(&self) -> Most {
        *self.most.get_or_init(|| {
            let mut most = Most::default();
            for step in &self.steps {
                most.operations = most.operations.saturating_add(1);
                most.iterations = most.iterations.saturating_add(step.times);
                for body in &step.bodies {
                    let one = body.plan.most();
                    let times = step.times.max(1);
                    most.operations =
                        (most.operations).saturating_add(one.operations.saturating_mul(times));
                    most.iterations =
                        (most.iterations).saturating_add(one.iterations.saturating_mul(times));
                }
            }
            most
        })
    }

    /// The steps that give the same in every run of the graph whose inputs
    /// differ only in `varying`: pure steps that are given nothing else, in
    /// any way.
    pub(crate) fn invariant(&self, varying: &BTreeSet<&str>) -> Vec<bool> {
        fn fixed(
            source: &Source,
            plan: &Plan,
            varying: &BTreeSet<&str>,
            slots: &BTreeSet<usize>,
            variables: &[bool],
        ) -> bool {
            match source {
                Source::Const(_) => true,
                Source::Slot(slot) => slots.contains(slot),
                Source::WorkflowInput(index) => (plan.inputs.get(*index))
                    .is_some_and(|input| !varying.contains(input.id.as_str())),
                Source::Variable(index) => variables.get(*index).copied().unwrap_or(false),
                Source::Expression(expression) => (expression.compiled.references().iter())
                    .all(|reference| fixed(reference, plan, varying, slots, variables)),
            }
        }
        let mut slots = BTreeSet::new();
        let mut result = vec![false; self.steps.len()];
        for (index, step) in self.steps.iter().enumerate() {
            // Which variables are fixed as far as the steps so far tell. One
            // that reads a later step is not read by this one.
            let mut variables = vec![false; self.variables.len()];
            loop {
                let mut changed = false;
                for (at, variable) in self.variables.iter().enumerate() {
                    if variables[at] {
                        continue;
                    }
                    let now = match &variable.kind {
                        VariableKind::Constant | VariableKind::Configuration { .. } => true,
                        VariableKind::State { .. } => false,
                        VariableKind::Computed { source, .. } => {
                            fixed(source, self, varying, &slots, &variables)
                        }
                    };
                    variables[at] = now;
                    changed |= now;
                }
                if !changed {
                    break;
                }
            }
            let pure = step.capabilities.deterministic
                && !step.capabilities.stateful
                && !step.capabilities.side_effects
                && step.writes.is_none();
            let given = (step.inputs.iter())
                .all(|input| fixed(&input.source, self, varying, &slots, &variables));
            if pure && given && step.deps.iter().all(|dep| result[*dep]) {
                result[index] = true;
                slots.extend(step.outputs.iter().map(|output| output.slot));
            }
        }
        result
    }

    /// The steps that have to run for the nodes in `target`: they and
    /// everything they depend on.
    pub(crate) fn needed_for(&self, target: &BTreeSet<NodeId>) -> Vec<bool> {
        let mut needed: Vec<bool> = self
            .steps
            .iter()
            .map(|step| target.contains(&step.node))
            .collect();
        for index in (0..self.steps.len()).rev() {
            if needed[index] {
                for dep in &self.steps[index].deps {
                    needed[*dep] = true;
                }
            }
        }
        needed
    }

    /// What a step is, without what it is given: node type and settings,
    /// resolved types, the version of everything it is made with, and for a
    /// structured operation the subgraphs it runs.
    pub(crate) fn step_identity(&self, index: usize) -> ContentKey {
        let step = &self.steps[index];
        *step.identity.get_or_init(|| {
            let mut builder = KeyBuilder::new("what");
            builder
                .text(&self.made_with)
                .text(step.node_type.as_str())
                .text(&step.settings);
            for (port, ty) in &step.output_types {
                builder.text(port.as_str()).text(&ty.to_string());
            }
            for body in &step.bodies {
                builder.key(&body.plan.identity());
            }
            builder.finish()
        })
    }

    /// What the graph computes: its steps and how they are connected. Names
    /// and descriptions do not matter.
    pub(crate) fn identity(&self) -> ContentKey {
        *self.identity.get_or_init(|| {
            let mut builder = KeyBuilder::new("graph");
            for (index, step) in self.steps.iter().enumerate() {
                builder
                    .key(&self.step_identity(index))
                    .text(step.node.as_str());
                for input in &step.inputs {
                    builder.text(input.port.as_str());
                    describe_source(&mut builder, &input.source);
                    builder.text(&format!("{:?}", input.conversion));
                }
                for dep in &step.deps {
                    builder.number(*dep as u64);
                }
                builder.number(step.writes.map_or(u64::MAX, |w| w as u64));
            }
            let value = |builder: &mut KeyBuilder, value: &Option<Value>| match value {
                Some(value) => describe_constant(builder, value),
                None => {
                    builder.text("none");
                }
            };
            for input in &self.inputs {
                builder.text(input.id.as_str()).text(&input.ty.to_string());
                value(&mut builder, &input.default);
            }
            for variable in &self.variables {
                builder
                    .text(variable.id.as_str())
                    .text(&variable.ty.to_string());
                match &variable.kind {
                    VariableKind::Constant => {
                        builder.text("constant");
                    }
                    VariableKind::Configuration { default: initial }
                    | VariableKind::State { initial } => value(&mut builder, initial),
                    VariableKind::Computed { source, conversion } => {
                        describe_source(&mut builder, source);
                        builder.text(&format!("{conversion:?}"));
                    }
                }
            }
            for output in &self.outputs {
                builder
                    .text(output.id.as_str())
                    .number(output.slot as u64)
                    .text(&format!("{:?}", output.conversion));
            }
            builder.finish()
        })
    }
}

/// A constant that cannot be told by its content makes a graph that is never
/// taken for another.
fn describe_constant(builder: &mut KeyBuilder, value: &Value) {
    static UNKNOWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    match content_key(value) {
        Some(key) => builder.key(&key),
        None => builder
            .text("unknown")
            .number(UNKNOWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
    };
}

fn describe_source(builder: &mut KeyBuilder, source: &Source) {
    match source {
        Source::Const(value) => {
            builder.text("constant");
            describe_constant(builder, value);
        }
        Source::Slot(slot) => {
            builder.text("slot").number(*slot as u64);
        }
        Source::WorkflowInput(index) => {
            builder.text("input").number(*index as u64);
        }
        Source::Variable(index) => {
            builder.text("variable").number(*index as u64);
        }
        Source::Expression(expression) => {
            builder.text("expression").text(&expression.text);
            for reference in expression.compiled.references() {
                describe_source(builder, reference);
            }
        }
    }
}

pub(crate) struct Step {
    pub node: NodeId,
    pub node_type: NodeTypeId,
    pub factory: Arc<dyn NodeFactory>,
    pub inputs: Vec<StepInput>,
    pub outputs: Vec<StepOutput>,
    /// The resolved type of every output port, handed to the node.
    pub output_types: Vec<(PortId, Type)>,
    /// Indices of the steps this step reads from or is ordered after: it runs
    /// only when they succeeded.
    pub deps: Vec<usize>,
    /// The steps that have to be done before this one starts: `deps`, and for
    /// a step with effects the ones before it that have effects or look at
    /// files, and the other way round, whether they succeeded or not.
    pub waits: Vec<usize>,
    /// The steps that wait for this one.
    pub dependents: Vec<usize>,
    /// The state variable this step writes its first output to.
    pub writes: Option<usize>,
    /// The subgraphs a structured operation runs (the debugger keeps the
    /// values of this graph for pauses inside them).
    pub bodies: Vec<StepBody>,
    /// How often the bodies can run at most, for a loop or a `try`; else 0.
    pub times: u64,
    /// What is known of a loop beforehand.
    pub loops: Option<LoopFacts>,
    /// What the node declares, for an operation with everything inside it.
    /// Only a node with side effects reaches the resources the host gave the
    /// run.
    pub capabilities: Capabilities,
    /// What makes the node what it is beside its type: the settings of a
    /// structured operation.
    pub settings: String,
    pub identity: OnceLock<ContentKey>,
    /// The highest diagnostic level among this node's diagnostic outputs
    /// that something reads (another node, an expression, a variable, a
    /// published output): the node runs at least at this level, whatever
    /// the run asks for, so a consumed output is never left unfilled
    /// (ADR 0045).
    pub required_diagnostics: Option<ov_core::DiagnosticLevel>,
}

/// What is known of a loop before it runs.
pub(crate) struct LoopFacts {
    /// Its iterations cannot see each other.
    pub apart: bool,
    /// The steps of the body that give the same in every iteration.
    pub once: Vec<bool>,
}

impl LoopFacts {
    fn of(kind: &NodeKind, capabilities: Capabilities, body: Option<&Arc<Plan>>) -> Option<Self> {
        let (item, index, carry, stop) = match kind {
            NodeKind::ForEach(o) => (Some(&o.item), o.index.as_ref(), &o.carry, None),
            NodeKind::Repeat(o) => (None, o.index.as_ref(), &o.carry, o.stop.as_ref()),
            _ => return None,
        };
        let varying = (item.into_iter().chain(index).chain(carry))
            .map(InterfaceId::as_str)
            .collect();
        Some(Self {
            apart: carry.is_empty()
                && stop.is_none()
                && !capabilities.side_effects
                && !capabilities.stateful,
            once: body?.invariant(&varying),
        })
    }
}

/// A subgraph a step can run, and what it is to the step (`then`, `body`).
pub(crate) struct StepBody {
    pub role: String,
    pub subgraph: SubgraphId,
    pub plan: Arc<Plan>,
}

pub(crate) struct StepInput {
    pub port: PortId,
    pub source: Source,
    pub conversion: Option<Conversion>,
    /// How a constant is recognised, once asked for.
    pub constant: OnceLock<Option<ContentKey>>,
}

pub(crate) enum Source {
    /// A constant, already decoded as the port's type.
    Const(Value),
    Slot(usize),
    WorkflowInput(usize),
    /// A configuration or execution variable (constants are folded into
    /// [`Source::Const`]).
    Variable(usize),
    /// A checked expression; its references are sources of the other kinds.
    Expression(Box<PlanExpression>),
}

pub(crate) struct PlanExpression {
    pub compiled: Compiled<Source>,
    /// The text as written, to say where an evaluation failed. It is never
    /// parsed again.
    pub text: Arc<str>,
}

pub(crate) struct PlanVariable {
    pub id: VariableId,
    pub ty: Type,
    pub check: ValueCheck,
    pub kind: VariableKind,
    /// Variables this one reads directly; they are evaluated first.
    pub reads: Vec<usize>,
}

pub(crate) enum VariableKind {
    /// Folded into its readers; listed so a run can refuse to override it.
    Constant,
    /// Set by the caller of a run, else the default.
    Configuration { default: Option<Value> },
    /// Evaluated at most once per run, when first read.
    Computed {
        source: Source,
        conversion: Option<Conversion>,
    },
    /// Mutable: every execution of the graph starts with `initial`.
    State { initial: Option<Value> },
}

pub(crate) struct StepOutput {
    pub port: PortId,
    pub ty: Type,
    pub check: ValueCheck,
    pub slot: usize,
    /// The output is diagnostic: filled only at this level or above.
    pub diagnostic: Option<ov_core::DiagnosticLevel>,
}

pub(crate) struct PlanInput {
    pub id: InterfaceId,
    pub ty: Type,
    pub check: ValueCheck,
    pub default: Option<Value>,
}

pub(crate) struct PlanOutput {
    pub id: InterfaceId,
    pub unit: Option<String>,
    pub slot: usize,
    /// Index of the step that produces the value.
    pub step: usize,
    pub conversion: Option<Conversion>,
}

/// The concrete types one node instance has in its workflow. Ports whose
/// type could not be resolved are absent.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct NodeTypes {
    /// The inferred or chosen argument of every resolved type parameter.
    pub type_args: BTreeMap<TypeVarId, Type>,
    pub inputs: BTreeMap<PortId, Type>,
    pub outputs: BTreeMap<PortId, Type>,
    /// The type of the expression bound to an input, where one is bound
    /// and it type-checks.
    pub expressions: BTreeMap<PortId, Type>,
}

/// What the compiler found out about one graph: the workflow's own or a
/// subgraph's. Available even when the graph has errors.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GraphAnalysis {
    /// Resolved types per node instance. Nodes of unregistered types are
    /// absent.
    pub node_types: BTreeMap<NodeId, NodeTypes>,
    /// The type of the source expression of every variable that has one
    /// which type-checks.
    pub variable_expressions: BTreeMap<VariableId, Type>,
    /// The ports of every node that is a structured operation, derived
    /// from the subgraphs it runs. Nodes of a registered type are
    /// described by the registry instead.
    pub definitions: BTreeMap<NodeId, NodeDefinition>,
    /// The subgraphs every structured operation can run, in the order the
    /// node names them, whether or not they exist.
    pub bodies: BTreeMap<NodeId, Vec<OperationBody>>,
    /// What an editor may change about those subgraphs.
    pub body_choices: BTreeMap<NodeId, BodyChoices>,
    /// Order and sections of all inputs and outputs the graph declares.
    pub interface: Interface,
}

impl GraphAnalysis {
    /// What only concerns whoever looks at the graph. The plan is made
    /// before and without it.
    fn present(&mut self, graph: Graph<'_>, subgraphs: &BTreeMap<SubgraphId, Subgraph>) {
        self.interface = graph.interface.resolved(graph);
        for (id, definition) in &mut self.definitions {
            if let Some(instance) = graph.nodes.get(id) {
                crate::interface::arrange(definition, &instance.kind, subgraphs);
            }
        }
    }
}

/// One subgraph a structured operation can run.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OperationBody {
    /// What the subgraph is to the node: `body`, `then`, `else`,
    /// `case <value>`, `default`. [`crate::NestedRun::label`] uses the same
    /// names.
    pub role: String,
    pub subgraph: SubgraphId,
    /// For a case of a `match`: its value, by which it is changed or
    /// removed (`set_body`).
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub case: Option<Literal>,
}

/// Outcome of [`compile`].
pub struct CompileResult {
    /// Present only if `diagnostics` contains no errors.
    pub plan: Option<Plan>,
    /// Diagnostics of the workflow and of all its subgraphs; those of a
    /// subgraph name it in their location.
    pub diagnostics: Vec<Diagnostic>,
    /// Resolved types per node instance of the workflow's own graph,
    /// available even when the workflow has errors. Nodes of unregistered
    /// types are absent.
    pub node_types: BTreeMap<NodeId, NodeTypes>,
    /// The type of the source expression of every variable that has one
    /// which type-checks.
    pub variable_expressions: BTreeMap<VariableId, Type>,
    /// The ports of the structured operations in the workflow's own graph.
    pub definitions: BTreeMap<NodeId, NodeDefinition>,
    /// The subgraphs the structured operations in the workflow's own graph
    /// can run.
    pub bodies: BTreeMap<NodeId, Vec<OperationBody>>,
    /// What an editor may change about the subgraphs of each of them.
    pub body_choices: BTreeMap<NodeId, BodyChoices>,
    /// Order and sections of all inputs and outputs of the workflow.
    pub interface: Interface,
    /// The same for every subgraph.
    pub subgraphs: BTreeMap<SubgraphId, GraphAnalysis>,
}

impl CompileResult {
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

enum Resolved {
    Const(Value),
    Node(NodeId, PortId),
    Input(usize),
    Variable(usize),
    Expression(Box<Compiled<Resolved>>, Arc<str>),
}

/// Every expression of a workflow, parsed once per compilation and keyed by
/// its text.
type Parsed<'a> = BTreeMap<&'a str, Result<Expr, ExprError>>;

fn parse_expressions<'a>(workflow: Graph<'a>) -> Parsed<'a> {
    let node_bindings = workflow
        .nodes
        .values()
        .flat_map(|instance| instance.inputs.values());
    let variable_sources = workflow
        .variables
        .values()
        .filter_map(|variable| variable.source.as_ref());
    let mut parsed = Parsed::new();
    for binding in node_bindings.chain(variable_sources) {
        if let Binding::Expression(text) = binding {
            parsed
                .entry(text.as_str())
                .or_insert_with(|| ov_expr::parse(text));
        }
    }
    parsed
}

/// The text of an expression with some of its references replaced, or
/// `None` if the text is not an expression. `replace` is asked once per
/// occurrence of a variable, a workflow input or a node output and returns
/// `None` to keep it. Used by refactorings that rename or move what an
/// expression refers to.
pub fn rewrite_expression(
    text: &str,
    replace: impl FnMut(&ov_expr::Reference) -> Option<ov_expr::Reference>,
) -> Option<String> {
    ov_expr::parse(text)
        .ok()
        .map(|expression| expression.rewrite(text, replace))
}

/// What a binding reads directly. Names that are not valid identifiers
/// cannot refer to anything and are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindingDependencies {
    pub nodes: BTreeSet<NodeId>,
    pub variables: BTreeSet<VariableId>,
    pub inputs: BTreeSet<InterfaceId>,
}

/// What `binding` reads directly: the other end of a connection, or every
/// name an expression mentions. An expression that does not parse reads
/// nothing.
pub fn binding_dependencies(binding: &Binding) -> BindingDependencies {
    match binding {
        Binding::Expression(text) => match ov_expr::parse(text) {
            Ok(expr) => dependencies(binding, Some(&expr)),
            Err(_) => BindingDependencies::default(),
        },
        other => dependencies(other, None),
    }
}

fn dependencies(binding: &Binding, expr: Option<&Expr>) -> BindingDependencies {
    let mut found = BindingDependencies::default();
    match binding {
        Binding::Const(_) => {}
        Binding::Connection { node, .. } => {
            found.nodes.insert(node.clone());
        }
        Binding::Input(input) => {
            found.inputs.insert(input.clone());
        }
        Binding::Variable(variable) => {
            found.variables.insert(variable.clone());
        }
        Binding::Expression(_) => {
            if let Some(expr) = expr {
                let references = expr.references();
                found.nodes = references
                    .outputs
                    .iter()
                    .filter_map(|(node, _)| NodeId::new(node).ok())
                    .collect();
                found.variables = references
                    .variables
                    .iter()
                    .filter_map(|name| VariableId::new(name).ok())
                    .collect();
                found.inputs = references
                    .inputs
                    .iter()
                    .filter_map(|name| InterfaceId::new(name).ok())
                    .collect();
            }
        }
    }
    found
}

fn parsed_dependencies(binding: &Binding, parsed: &Parsed<'_>) -> BindingDependencies {
    let expr = match binding {
        Binding::Expression(text) => parsed.get(text.as_str()).and_then(|r| r.as_ref().ok()),
        _ => None,
    };
    dependencies(binding, expr)
}

/// A diagnostic as one line of text. One that is about part of an
/// expression also says where: line, column and the text concerned.
pub fn describe_diagnostic(workflow: &Workflow, diagnostic: &Diagnostic) -> String {
    let location = &diagnostic.location;
    let graph = workflow.graph_of(location.subgraph.as_ref());
    let binding = match (graph, &location.node, &location.port, &location.variable) {
        (Some(graph), Some(node), Some(port), _) => graph
            .nodes
            .get(node)
            .and_then(|instance| instance.inputs.get(port)),
        (Some(graph), _, _, Some(variable)) => graph
            .variables
            .get(variable)
            .and_then(|declaration| declaration.source.as_ref()),
        _ => None,
    };
    let excerpt = match (binding, location.span) {
        (Some(Binding::Expression(text)), Some(span)) => text
            .get(span.start..span.end)
            .map(|excerpt| (ov_expr::position(text, span.start), excerpt)),
        _ => None,
    };
    match excerpt {
        Some(((line, column), "")) => format!("{diagnostic} (at {line}:{column})"),
        Some(((line, column), excerpt)) => {
            format!("{diagnostic} (at {line}:{column}, `{excerpt}`)")
        }
        None => diagnostic.to_string(),
    }
}

fn expression_diagnostic(error: ExprError) -> Diagnostic {
    Diagnostic::error(error.kind.code(), error.message).at_span(error.span)
}

/// A variable declaration after validation.
struct DeclaredVariable<'a> {
    id: &'a VariableId,
    decl: &'a Variable,
    /// False if the variable cannot be read; the reason has been reported.
    usable: bool,
    /// The value of a constant or the default of a configuration variable.
    value: Option<Value>,
    /// Variables the source reads directly.
    reads: BTreeSet<usize>,
    /// Nodes that must have run before the variable can be evaluated,
    /// including those reached through other variables.
    node_deps: BTreeSet<&'a NodeId>,
}

/// Validates the variable declarations and works out what each variable
/// depends on. Sources are type-checked later, once the nodes are typed:
/// readers only need the declared type.
fn declare_variables<'a>(
    workflow: Graph<'a>,
    registry: &Registry,
    parsed: &Parsed<'_>,
    in_subgraph: bool,
    diags: &mut Vec<Diagnostic>,
) -> Vec<DeclaredVariable<'a>> {
    let invalid = |message: &str| Diagnostic::error("invalid-variable", message);
    let mut declared: Vec<DeclaredVariable<'a>> = Vec::with_capacity(workflow.variables.len());
    for (id, decl) in workflow.variables {
        let mut problems: Vec<Diagnostic> = Vec::new();
        if in_subgraph && decl.scope == VariableScope::Configuration {
            problems.push(invalid(
                "a subgraph cannot declare configuration variables; declare an input instead",
            ));
        }
        let typed = match type_problem(registry, &decl.ty) {
            Some(problem) => {
                problems.push(problem);
                false
            }
            None => true,
        };
        let decode = |literal: &Literal, what: &str, problems: &mut Vec<Diagnostic>| {
            if !typed {
                return None;
            }
            match registry.value_from_literal(literal, &decl.ty) {
                Ok(decoded) => Some(decoded),
                Err(e) => {
                    problems.push(Diagnostic::error("type-mismatch", format!("{what}: {e}")));
                    None
                }
            }
        };
        let mut value = None;
        match decl.scope {
            VariableScope::Constant => {
                if decl.source.is_some() {
                    problems.push(invalid(
                        "a constant variable takes its value from the workflow and cannot have a source",
                    ));
                }
                match &decl.value {
                    Some(literal) => value = decode(literal, "value", &mut problems),
                    None => problems.push(invalid("a constant variable needs a value")),
                }
            }
            VariableScope::Configuration => {
                if decl.source.is_some() {
                    problems.push(invalid(
                        "a configuration variable is set by the caller of a run and cannot have a source",
                    ));
                }
                match &decl.value {
                    Some(literal) => value = decode(literal, "default value", &mut problems),
                    None if typed => value = registry.default_value(&decl.ty),
                    None => {}
                }
            }
            VariableScope::Execution => {
                if decl.value.is_some() {
                    problems.push(invalid(
                        "an execution variable is computed in every run and cannot have a stored value",
                    ));
                }
                if decl.source.is_none() {
                    problems.push(invalid("an execution variable needs a source"));
                }
            }
            VariableScope::State => {
                if decl.source.is_some() {
                    problems.push(invalid(
                        "a state variable is written by `set` nodes and cannot have a source",
                    ));
                }
                if let Some(literal) = &decl.value {
                    value = decode(literal, "initial value", &mut problems);
                }
            }
        }
        let usable = problems.is_empty();
        diags.extend(problems.into_iter().map(|problem| problem.at_variable(id)));
        declared.push(DeclaredVariable {
            id,
            decl,
            usable,
            value,
            reads: BTreeSet::new(),
            node_deps: BTreeSet::new(),
        });
    }

    let index: BTreeMap<&VariableId, usize> = declared
        .iter()
        .enumerate()
        .map(|(position, variable)| (variable.id, position))
        .collect();
    let mut edges: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (position, variable) in declared.iter().enumerate() {
        let reads = edges.entry(position).or_default();
        if let Some(source) = &variable.decl.source {
            for referenced in parsed_dependencies(source, parsed).variables {
                if let Some(&other) = index.get(&referenced) {
                    reads.insert(other);
                }
            }
        }
    }
    // An execution variable is evaluated once, when it is first read: what
    // it would see of a state variable would depend on who reads it first.
    let mut frozen: Vec<(usize, usize)> = Vec::new();
    for (position, reads) in &edges {
        for other in reads {
            if declared[*other].decl.scope == VariableScope::State {
                frozen.push((*position, *other));
            }
        }
    }
    for (position, other) in frozen {
        diags.push(
            invalid(&format!(
                "an execution variable is computed once per run and cannot read the state variable `{}`; read the state where its value is needed",
                declared[other].id
            ))
            .at_variable(declared[position].id),
        );
        declared[position].usable = false;
    }
    let order = topological_order(&edges);
    if order.len() < declared.len() {
        let cyclic = cycle_members(&edges, &order);
        let names: Vec<String> = cyclic
            .iter()
            .map(|position| format!("`{}`", declared[*position].id))
            .collect();
        let mut diagnostic = Diagnostic::error(
            "variable-cycle",
            format!(
                "variables {} are defined in terms of each other",
                names.join(", ")
            ),
        );
        if let Some(first) = cyclic.first() {
            diagnostic = diagnostic.at_variable(declared[*first].id);
        }
        diags.push(diagnostic);
        let ordered: BTreeSet<usize> = order.iter().copied().collect();
        for (position, variable) in declared.iter_mut().enumerate() {
            if !ordered.contains(&position) {
                variable.usable = false;
            }
        }
    }
    for position in order {
        let Some(source) = &declared[position].decl.source else {
            continue;
        };
        let mut node_deps: BTreeSet<&NodeId> = BTreeSet::new();
        for node in parsed_dependencies(source, parsed).nodes {
            if let Some((key, _)) = workflow.nodes.get_key_value(&node) {
                node_deps.insert(key);
            }
        }
        let reads = edges.remove(&position).unwrap_or_default();
        for other in &reads {
            node_deps.extend(declared[*other].node_deps.iter().copied());
        }
        declared[position].reads = reads;
        declared[position].node_deps = node_deps;
    }
    declared
}

struct ResolvedInput {
    port: PortId,
    source: Resolved,
    conversion: Option<Conversion>,
}

fn convertible(
    registry: &Registry,
    from: &Type,
    to: &Type,
) -> Result<Option<Conversion>, Box<Diagnostic>> {
    match registry.compatibility(from, to) {
        Compatibility::Identical => Ok(None),
        Compatibility::Implicit(conversion) => Ok(Some(conversion)),
        Compatibility::Incompatible => Err(Box::new(match registry.dimension_conflict(from, to) {
            Some(conflict) => Diagnostic::error(
                "dimension-mismatch",
                format!("expected `{to}` but the source is `{from}`: {conflict}"),
            ),
            None => Diagnostic::error(
                "type-mismatch",
                format!("expected `{to}` but the source is `{from}`"),
            ),
        })),
    }
}

/// Where an input port gets its value, with the type the source provides.
enum Sourced {
    /// A constant or the definition's default: typed by the port.
    Literal(Literal),
    /// Nothing is bound and there is no default.
    Missing,
    /// A typed source.
    Typed(Resolved, Type),
    /// The binding is wrong; the diagnostic says why.
    Invalid(Diagnostic),
    /// The expression is wrong, possibly in several places.
    Rejected(Vec<Diagnostic>),
    /// The source cannot be typed because of a problem reported elsewhere.
    Unknown,
}

/// Type-parameter inference for one node instance.
///
/// Rules, in order:
/// 1. An explicit `type_args` entry fixes its parameter.
/// 2. Each input, in declaration order, is matched structurally against the
///    type of its source. A parameter met for the first time is bound to
///    the type found at its position.
/// 3. A parameter bound at the top level of a port (`t`, not `list<t>`) may
///    be widened by a later source if the earlier type converts implicitly
///    to the later one (an `int` source followed by a `float` source gives
///    `float`). A later source that converts implicitly to the bound type is
///    accepted as it is. Anything else is a conflict.
/// 4. A parameter still unbound takes the natural type of a scalar constant
///    bound to a port whose type is exactly that parameter.
///
/// Inference never looks at what a node's outputs are connected to.
mod infer {
    use super::*;

    pub struct Bound {
        pub ty: Type,
        /// Human-readable origin, for conflict messages.
        pub origin: String,
        pub widenable: bool,
    }

    #[derive(Default)]
    pub struct Inference {
        pub bindings: BTreeMap<TypeVarId, Bound>,
        /// Port, diagnostic code and message.
        pub conflicts: Vec<(PortId, &'static str, String)>,
        /// Sources whose type does not have the shape the port requires
        /// (an `int` where a `list<t>` is expected).
        pub mismatches: Vec<(PortId, String)>,
    }

    impl Inference {
        pub fn substitution(&self) -> BTreeMap<TypeVarId, Type> {
            self.bindings
                .iter()
                .map(|(var, bound)| (var.clone(), bound.ty.clone()))
                .collect()
        }

        pub fn unify(
            &mut self,
            registry: &Registry,
            port: &PortId,
            pattern: &Type,
            actual: &Type,
            top_level: bool,
        ) {
            match pattern {
                Type::Named(_) => {}
                Type::Applied { ctor, args } => {
                    match actual {
                        Type::Applied {
                            ctor: actual_ctor,
                            args: actual_args,
                        } if ctor == actual_ctor && args.len() == actual_args.len() => {
                            for (pattern, actual) in args.iter().zip(actual_args) {
                                self.unify(registry, port, pattern, actual, false);
                            }
                        }
                        // Only a pattern that still contains parameters
                        // needs reporting here; a concrete one is checked
                        // against its source like any other port.
                        _ if !pattern.is_concrete() => self.mismatches.push((
                            port.clone(),
                            format!("expected `{pattern}` but the source supplies `{actual}`"),
                        )),
                        _ => {}
                    }
                }
                Type::Var { var } => {
                    let origin = format!("input `{port}`");
                    let Some(existing) = self.bindings.get_mut(var) else {
                        self.bindings.insert(
                            var.clone(),
                            Bound {
                                ty: actual.clone(),
                                origin,
                                widenable: top_level,
                            },
                        );
                        return;
                    };
                    if &existing.ty == actual {
                        return;
                    }
                    let implicit = |from: &Type, to: &Type| {
                        matches!(registry.compatibility(from, to), Compatibility::Implicit(_))
                    };
                    if top_level && implicit(actual, &existing.ty) {
                        return;
                    }
                    if existing.widenable && implicit(&existing.ty, actual) {
                        existing.ty = actual.clone();
                        existing.origin = origin;
                        return;
                    }
                    let (code, detail) = match registry.dimension_conflict(actual, &existing.ty) {
                        Some(conflict) => ("dimension-mismatch", format!(": {conflict}")),
                        None => ("type-conflict", String::new()),
                    };
                    self.conflicts.push((
                        port.clone(),
                        code,
                        format!(
                            "type parameter `{var}` is `{}` ({}) but this input supplies `{actual}`{detail}",
                            existing.ty, existing.origin
                        ),
                    ));
                }
            }
        }
    }

    /// The type a scalar constant has when nothing else says what it is.
    pub fn natural_type(literal: &Literal) -> Option<Type> {
        use ov_core::core_types;
        Some(match literal {
            Literal::Bool(_) => core_types::BOOL.into(),
            Literal::Int(_) => core_types::INT.into(),
            Literal::Float(_) => core_types::FLOAT.into(),
            Literal::String(_) => core_types::STRING.into(),
            Literal::Null | Literal::List(_) | Literal::Map(_) => return None,
        })
    }
}

fn type_problem(registry: &Registry, ty: &Type) -> Option<Diagnostic> {
    registry.check_type(ty).err().map(|error| match error {
        ov_core::TypeError::Unknown(id) => {
            Diagnostic::error("unknown-type", format!("type `{id}` is not registered"))
        }
        other => Diagnostic::error("invalid-type", other.to_string()),
    })
}

/// Where a node gets its ports and its implementation from.
enum Def<'a> {
    /// A node type from the registry.
    Registered(&'a RegisteredNode),
    /// A structured operation: its ports follow from the subgraphs it runs.
    Operation(Box<Operation>),
}

struct Operation {
    definition: NodeDefinition,
    /// Absent while a subgraph the operation runs does not compile.
    factory: Option<Arc<dyn NodeFactory>>,
}

impl Def<'_> {
    fn definition(&self) -> &NodeDefinition {
        match self {
            Def::Registered(registered) => &registered.definition,
            Def::Operation(operation) => &operation.definition,
        }
    }

    fn factory(&self) -> Option<Arc<dyn NodeFactory>> {
        match self {
            Def::Registered(registered) => Some(Arc::clone(&registered.factory)),
            Def::Operation(operation) => operation.factory.clone(),
        }
    }
}

/// A subgraph as the graphs that run it see it.
struct CompiledSubgraph {
    inputs: Vec<InputDefinition>,
    outputs: Vec<OutputDefinition>,
    name: String,
    description: String,
    /// What running the subgraph can do, from the nodes in it.
    capabilities: Capabilities,
    /// Absent if the subgraph has errors.
    plan: Option<Arc<Plan>>,
}

/// The identifier a subgraph interface has as a port of the node that runs
/// the subgraph. Both kinds of identifier have the same syntax.
fn port_of(interface: &InterfaceId) -> Option<PortId> {
    PortId::new(interface.as_str()).ok()
}

impl CompiledSubgraph {
    /// The interface alone; the body is compiled later.
    fn interface(subgraph: &Subgraph) -> Self {
        let inputs = subgraph
            .inputs
            .iter()
            .filter_map(|(id, decl)| {
                let mut input = InputDefinition::new(port_of(id)?, id.as_str(), decl.ty.clone())
                    .with_description(decl.description.clone());
                input.default = decl.default.clone();
                Some(input)
            })
            .collect();
        let outputs = subgraph
            .outputs
            .iter()
            .filter_map(|(id, decl)| {
                Some(
                    OutputDefinition::new(port_of(id)?, id.as_str(), decl.ty.clone())
                        .with_description(decl.description.clone()),
                )
            })
            .collect();
        Self {
            inputs,
            outputs,
            name: subgraph.name.clone(),
            description: subgraph.description.clone(),
            capabilities: Capabilities::PURE,
            plan: None,
        }
    }
}

/// The definition every structured operation of one kind reports as its
/// node type. These identifiers name constructs of the engine; nothing is
/// registered under them.
fn operation_type(kind: &NodeKind) -> NodeTypeId {
    match kind {
        NodeKind::Node { ty, .. } => ty.clone(),
        NodeKind::Call { .. } => NodeTypeId::from_static("core.call"),
        NodeKind::If(_) => NodeTypeId::from_static("core.if"),
        NodeKind::Match(_) => NodeTypeId::from_static("core.match"),
        NodeKind::ForEach(_) => NodeTypeId::from_static("core.for_each"),
        NodeKind::Repeat(_) => NodeTypeId::from_static("core.repeat"),
        NodeKind::Try(_) => NodeTypeId::from_static("core.try"),
        NodeKind::Set { .. } => NodeTypeId::from_static("core.set"),
    }
}

/// How a loop uses the interface of its body.
struct LoopShape<'a> {
    /// `for_each`: the body input that receives the item.
    item: Option<&'a InterfaceId>,
    index: Option<&'a InterfaceId>,
    carry: &'a BTreeSet<InterfaceId>,
    keep: Option<&'a InterfaceId>,
    stop: Option<&'a InterfaceId>,
    max_iterations: u64,
}

/// Derives the ports of a loop from the interface of its body and checks
/// that the loop uses that interface consistently. Returns what the node
/// needs at run time if it does.
fn loop_ports(
    id: &NodeId,
    definition: &mut NodeDefinition,
    body: &SubgraphId,
    compiled: &CompiledSubgraph,
    shape: &LoopShape<'_>,
    diags: &mut Vec<Diagnostic>,
) -> Option<ops::LoopSpec> {
    let mut ok = true;
    let mut bad = |message: String| {
        ok = false;
        diags.push(Diagnostic::error("invalid-loop", message).at_node(id));
    };
    let input = |name: &InterfaceId| {
        compiled
            .inputs
            .iter()
            .find(|i| i.id.as_str() == name.as_str())
    };
    let output = |name: &InterfaceId| {
        compiled
            .outputs
            .iter()
            .find(|o| o.id.as_str() == name.as_str())
    };
    let int = Type::from(core_types::INT);
    let boolean = Type::from(core_types::BOOL);

    if shape.max_iterations == 0 {
        bad("`max_iterations` must be at least 1".to_owned());
    }
    let item = shape.item.and_then(|name| {
        let found = input(name);
        if found.is_none() {
            bad(format!(
                "subgraph `{body}` has no input `{name}` to receive the item"
            ));
        }
        found
    });
    if let Some(name) = shape.index {
        match input(name) {
            Some(found) if found.ty != int => bad(format!(
                "the index is an integer, but input `{name}` of subgraph `{body}` is `{}`",
                found.ty
            )),
            Some(_) if shape.item == Some(name) => bad(format!(
                "input `{name}` of subgraph `{body}` cannot receive both the item and the index"
            )),
            Some(_) => {}
            None => bad(format!(
                "subgraph `{body}` has no input `{name}` to receive the index"
            )),
        }
    }
    for name in shape.carry {
        match (input(name), output(name)) {
            _ if shape.item == Some(name) || shape.index == Some(name) => bad(format!(
                "`{name}` receives the item or the index and cannot be carried as well"
            )),
            (Some(taken), Some(given)) if taken.ty != given.ty => bad(format!(
                "carried value `{name}` enters subgraph `{body}` as `{}` but leaves it as `{}`",
                taken.ty, given.ty
            )),
            (Some(_), Some(_)) => {}
            _ => bad(format!(
                "a carried value is an input and an output of the body with the same name; subgraph `{body}` lacks one of them for `{name}`"
            )),
        }
    }
    for (role, name) in [("keep", shape.keep), ("stop", shape.stop)] {
        let Some(name) = name else { continue };
        match output(name) {
            Some(_) if shape.carry.contains(name) => bad(format!(
                "`{name}` is carried and cannot also be the `{role}` output"
            )),
            Some(found) if found.ty != boolean => bad(format!(
                "`{role}` names a boolean output, but output `{name}` of subgraph `{body}` is `{}`",
                found.ty
            )),
            Some(_) => {}
            None => bad(format!(
                "subgraph `{body}` has no output `{name}` for `{role}`"
            )),
        }
    }

    // The node's own ports, which the body must not also claim.
    let source = if shape.item.is_some() {
        Some(("items", item.map(|item| Type::list(item.ty.clone()))))
    } else if shape.stop.is_none() {
        Some(("count", Some(int.clone())))
    } else {
        None
    };
    let fixed = |name: &InterfaceId| shape.item == Some(name) || shape.index == Some(name);
    let mut inputs = Vec::new();
    if let Some((name, Some(ty))) = &source {
        let described = if *name == "items" {
            InputDefinition::new(PortId::from_static("items"), "Items", ty.clone())
                .with_description("The list the loop goes through, in order.")
        } else {
            InputDefinition::new(PortId::from_static("count"), "Count", ty.clone())
                .with_description("How many times the body runs.")
        };
        inputs.push(described);
    }
    for taken in &compiled.inputs {
        let Ok(name) = InterfaceId::new(taken.id.as_str()) else {
            continue;
        };
        if fixed(&name) {
            continue;
        }
        if source
            .as_ref()
            .is_some_and(|(reserved, _)| taken.id.as_str() == *reserved)
        {
            bad(format!(
                "input `{}` of subgraph `{body}` has the name of the loop's own input",
                taken.id
            ));
            continue;
        }
        inputs.push(taken.clone());
    }
    let mut outputs = Vec::new();
    let mut collected = Vec::new();
    for given in &compiled.outputs {
        let Ok(name) = InterfaceId::new(given.id.as_str()) else {
            continue;
        };
        if shape.carry.contains(&name) {
            outputs.push(given.clone());
            continue;
        }
        if shape.keep.is_some() && given.id.as_str() == "kept" {
            bad(format!(
                "output `kept` of subgraph `{body}` has the name of the loop's own output"
            ));
            continue;
        }
        let mut list = given.clone();
        list.ty = Type::list(given.ty.clone());
        outputs.push(list);
        collected.push((name, given.ty.clone()));
    }
    if let (Some(_), Some(item)) = (shape.keep, item) {
        outputs.push(
            OutputDefinition::new(
                PortId::from_static("kept"),
                "Kept",
                Type::list(item.ty.clone()),
            )
            .with_description("The items for which the body said to keep them, in order."),
        );
    }
    definition.inputs = inputs;
    definition.outputs = outputs;
    definition.capabilities = compiled.capabilities;
    let port = |name: &InterfaceId| port_of(name);
    if !ok {
        return None;
    }
    Some(ops::LoopSpec {
        item: match (shape.item, item) {
            (Some(name), Some(item)) => Some((port(name)?, item.ty.clone())),
            _ => None,
        },
        index: match shape.index {
            Some(name) => Some(port(name)?),
            None => None,
        },
        carry: shape.carry.iter().cloned().collect(),
        keep: shape.keep.cloned(),
        stop: shape.stop.cloned(),
        collected,
        max_iterations: shape.max_iterations,
        apart: shape.carry.is_empty()
            && shape.stop.is_none()
            && !compiled.capabilities.side_effects
            && !compiled.capabilities.stateful,
    })
}

fn union(all: Capabilities, one: Capabilities) -> Capabilities {
    Capabilities {
        stateful: all.stateful || one.stateful,
        deterministic: all.deterministic && one.deterministic,
        side_effects: all.side_effects || one.side_effects,
        // What is deterministic needs no files to be so; anything else has to
        // say that files are all it depends on.
        reads_files: (all.reads_files || one.reads_files)
            && (all.deterministic || all.reads_files)
            && (one.deterministic || one.reads_files),
    }
}

/// The interface of a node that runs exactly one of several subgraphs.
///
/// Inputs are the selector followed by every input any branch declares; a
/// branch receives the ones it declares. Outputs must be the same in every
/// branch, because whichever runs has to produce all of them. Returns
/// whether the branches agree.
fn merge_branches(
    id: &NodeId,
    definition: &mut NodeDefinition,
    selector: InputDefinition,
    branches: &[(String, &SubgraphId, &CompiledSubgraph)],
    diags: &mut Vec<Diagnostic>,
) -> bool {
    let mut agree = true;
    let mut inputs: BTreeMap<PortId, InputDefinition> = BTreeMap::new();
    let mut capabilities = Capabilities::PURE;
    for (role, subgraph, compiled) in branches {
        capabilities = union(capabilities, compiled.capabilities);
        for input in &compiled.inputs {
            let known = if input.id == selector.id {
                Some(&selector)
            } else {
                inputs.get(&input.id)
            };
            match known {
                Some(known) if known.ty != input.ty => {
                    agree = false;
                    diags.push(
                        Diagnostic::error(
                            "branch-input-mismatch",
                            format!(
                                "input `{}` is `{}` in subgraph `{subgraph}` ({role}) but `{}` elsewhere in this node",
                                input.id, input.ty, known.ty
                            ),
                        )
                        .at_node(id)
                        .at_port(&input.id),
                    );
                }
                Some(_) if input.id == selector.id => {}
                Some(known) => {
                    // A default is offered only where every branch agrees on it.
                    if known.default != input.default {
                        if let Some(entry) = inputs.get_mut(&input.id) {
                            entry.default = None;
                        }
                    }
                }
                None => {
                    inputs.insert(input.id.clone(), input.clone());
                }
            }
        }
    }
    let reference = branches.first();
    if let Some((first_role, first, reference)) = reference {
        for (role, subgraph, compiled) in branches.iter().skip(1) {
            let same = compiled.outputs.len() == reference.outputs.len()
                && compiled
                    .outputs
                    .iter()
                    .zip(&reference.outputs)
                    .all(|(a, b)| a.id == b.id && a.ty == b.ty);
            if !same {
                agree = false;
                let list = |outputs: &[OutputDefinition]| {
                    if outputs.is_empty() {
                        "nothing".to_owned()
                    } else {
                        outputs
                            .iter()
                            .map(|output| format!("`{}`: `{}`", output.id, output.ty))
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                };
                diags.push(
                    Diagnostic::error(
                        "branch-output-mismatch",
                        format!(
                            "every branch must produce the same outputs: subgraph `{first}` ({first_role}) produces {}, subgraph `{subgraph}` ({role}) produces {}",
                            list(&reference.outputs),
                            list(&compiled.outputs)
                        ),
                    )
                    .at_node(id),
                );
            }
        }
        definition.outputs = reference.outputs.clone();
    }
    definition.inputs = std::iter::once(selector)
        .chain(inputs.into_values())
        .collect();
    definition.capabilities = capabilities;
    agree
}

/// Builds the definition and the implementation of a structured operation
/// from the subgraphs it names.
fn operation(
    id: &NodeId,
    kind: &NodeKind,
    registry: &Registry,
    subgraphs: &BTreeMap<&SubgraphId, CompiledSubgraph>,
    variables: &BTreeMap<VariableId, Variable>,
    diags: &mut Vec<Diagnostic>,
) -> Option<Operation> {
    // Every subgraph the node names must exist; all missing ones are reported.
    let mut branches: Vec<(String, &SubgraphId, &CompiledSubgraph)> = Vec::new();
    let mut missing = false;
    for (role, subgraph) in kind.bodies() {
        match subgraphs.get(subgraph) {
            Some(compiled) => branches.push((role, subgraph, compiled)),
            None => {
                missing = true;
                diags.push(
                    Diagnostic::error(
                        "unknown-subgraph",
                        format!("subgraph `{subgraph}` does not exist"),
                    )
                    .at_node(id),
                );
            }
        }
    }
    if missing {
        return None;
    }
    let found = |subgraph: &SubgraphId| subgraphs.get(subgraph);
    let plans = |branches: &[(String, &SubgraphId, &CompiledSubgraph)]| {
        branches
            .iter()
            .map(|(role, subgraph, compiled)| {
                Some((
                    role.clone(),
                    (*subgraph).clone(),
                    Arc::clone(compiled.plan.as_ref()?),
                ))
            })
            .collect::<Option<Vec<_>>>()
    };
    let looped = |definition: NodeDefinition,
                  body: &SubgraphId,
                  shape: LoopShape<'_>,
                  diags: &mut Vec<Diagnostic>| {
        let mut definition = definition.with_category("Control flow");
        let compiled = subgraphs.get(body)?;
        let spec = loop_ports(id, &mut definition, body, compiled, &shape, diags);
        let factory = spec
            .zip(compiled.plan.as_ref())
            .map(|(spec, plan)| ops::looped(spec, body.clone(), Arc::clone(plan)));
        Some(Operation {
            definition,
            factory,
        })
    };
    match kind {
        NodeKind::Node { .. } => None,
        NodeKind::Set { variable } => {
            let Some(declared) = variables.get(variable) else {
                diags.push(
                    Diagnostic::error(
                        "unknown-variable",
                        format!("variable `{variable}` is not declared"),
                    )
                    .at_node(id),
                );
                return None;
            };
            let writable = declared.scope == VariableScope::State;
            if !writable {
                diags.push(
                    Diagnostic::error(
                        "not-writable",
                        format!(
                            "variable `{variable}` is not a state variable; only state variables can be set"
                        ),
                    )
                    .at_node(id),
                );
            }
            let value = PortId::from_static("value");
            Some(Operation {
                definition: NodeDefinition::new(operation_type(kind), "Set")
                    .with_description(
                        "Writes a state variable and passes the value on. Whatever reads \
                         or writes the same variable must be ordered before or after it.",
                    )
                    .with_category("State")
                    .with_input(
                        InputDefinition::new(value.clone(), "Value", declared.ty.clone())
                            .with_description("The new value of the variable."),
                    )
                    .with_output(
                        OutputDefinition::new(value, "Value", declared.ty.clone())
                            .with_description("The value that was written."),
                    ),
                factory: writable.then(ops::set),
            })
        }
        NodeKind::ForEach(operation) => looped(
            NodeDefinition::new(operation_type(kind), "For Each").with_description(
                "Runs a subgraph once for every item of a list, in order, and collects \
                 what it produces.",
            ),
            &operation.body,
            LoopShape {
                item: Some(&operation.item),
                index: operation.index.as_ref(),
                carry: &operation.carry,
                keep: operation.keep.as_ref(),
                stop: None,
                max_iterations: operation.max_iterations,
            },
            diags,
        ),
        NodeKind::Repeat(operation) => looped(
            NodeDefinition::new(operation_type(kind), "Repeat").with_description(
                "Runs a subgraph a number of times, or until it says to stop, handing \
                 values from one iteration to the next.",
            ),
            &operation.body,
            LoopShape {
                item: None,
                index: operation.index.as_ref(),
                carry: &operation.carry,
                keep: None,
                stop: operation.stop.as_ref(),
                max_iterations: operation.max_iterations,
            },
            diags,
        ),
        NodeKind::Try(operation) => {
            let error = PortId::from_static("error");
            let recovered = PortId::from_static("recovered");
            let mut definition = NodeDefinition::new(operation_type(kind), "Try")
                .with_description(
                    "Runs a subgraph and, if it fails in a way a workflow may handle, tries \
                     again or runs another subgraph instead.",
                )
                .with_category("Control flow");
            // What went wrong is supplied to the fallback by the node, the
            // way a selector is supplied to a branch.
            let supplied = InputDefinition::new(error.clone(), "Error", core_types::STRING);
            let mut agree = merge_branches(id, &mut definition, supplied, &branches, diags);
            definition.inputs.retain(|input| input.id != error);
            let mut bad = |message: String| {
                agree = false;
                diags.push(Diagnostic::error("invalid-try", message).at_node(id));
            };
            if operation.attempts == 0 {
                bad("`attempts` must be at least 1".to_owned());
            }
            if found(&operation.body)
                .is_some_and(|body| body.inputs.iter().any(|input| input.id == error))
            {
                bad(format!(
                    "input `error` of subgraph `{}` could never be supplied: only the fallback receives the failure",
                    operation.body
                ));
            }
            if operation.fallback.is_some() {
                if definition
                    .outputs
                    .iter()
                    .any(|output| output.id == recovered)
                {
                    bad("an output `recovered` has the name of the node's own output".to_owned());
                }
                definition.outputs.push(
                    OutputDefinition::new(recovered, "Recovered", core_types::BOOL)
                        .with_description("Whether the fallback produced the outputs."),
                );
            }
            let attempts = operation.attempts;
            let factory = plans(&branches).filter(|_| agree).map(|plans| {
                let mut plans = plans
                    .into_iter()
                    .map(|(_, subgraph, plan)| (subgraph, plan));
                ops::attempt(plans.next(), plans.next(), attempts)
            });
            Some(Operation {
                definition,
                factory: factory.flatten(),
            })
        }
        NodeKind::If(operation) => {
            let condition = PortId::from_static("condition");
            let mut definition = NodeDefinition::new(operation_type(kind), "If")
                .with_description(
                    "Runs one subgraph when the condition is true and another when it is false. \
                     The one that is not chosen does not run.",
                )
                .with_category("Control flow");
            let selector = InputDefinition::new(condition.clone(), "Condition", core_types::BOOL)
                .with_description("Decides which subgraph runs.");
            let mut agree = merge_branches(id, &mut definition, selector, &branches, diags);
            if operation.otherwise.is_none() && !definition.outputs.is_empty() {
                agree = false;
                diags.push(
                    Diagnostic::error(
                        "branch-output-mismatch",
                        format!(
                            "subgraph `{}` has outputs, so the node needs an `else` that produces them when the condition is false",
                            operation.then
                        ),
                    )
                    .at_node(id),
                );
            }
            let factory = plans(&branches).filter(|_| agree).map(|plans| {
                let mut arms: Vec<ops::Arm> = plans
                    .into_iter()
                    .zip([true, false])
                    .map(|((role, subgraph, plan), when)| ops::Arm {
                        when: Some(Value::Bool(when)),
                        label: role,
                        body: Some((subgraph, plan)),
                    })
                    .collect();
                if operation.otherwise.is_none() {
                    arms.push(ops::Arm {
                        when: Some(Value::Bool(false)),
                        label: "else".to_owned(),
                        body: None,
                    });
                }
                ops::branch(condition, arms)
            });
            Some(Operation {
                definition,
                factory,
            })
        }
        NodeKind::Match(operation) => {
            let value = PortId::from_static("value");
            let mut definition = NodeDefinition::new(operation_type(kind), "Match")
                .with_description(
                    "Runs the subgraph of the case that equals the value. The others do not run.",
                )
                .with_category("Control flow");
            let selector = InputDefinition::new(value.clone(), "Value", operation.ty.clone())
                .with_description("Compared with the cases, in order.");
            let mut agree = merge_branches(id, &mut definition, selector, &branches, diags);
            let cases = match_cases(id, operation, registry, diags);
            agree &= cases.is_some();
            let factory = plans(&branches)
                .zip(cases)
                .filter(|_| agree)
                .map(|(plans, cases)| {
                    let arms = plans
                        .into_iter()
                        .zip(cases.into_iter().map(Some).chain(std::iter::once(None)))
                        .map(|((role, subgraph, plan), when)| ops::Arm {
                            label: role,
                            when,
                            body: Some((subgraph, plan)),
                        })
                        .collect();
                    ops::branch(value, arms)
                });
            Some(Operation {
                definition,
                factory,
            })
        }
        NodeKind::Call { subgraph } => {
            let compiled = found(subgraph)?;
            let _ = &branches;
            let name = if compiled.name.is_empty() {
                subgraph.as_str()
            } else {
                compiled.name.as_str()
            };
            let mut definition = NodeDefinition::new(operation_type(kind), name)
                .with_description(compiled.description.clone())
                .with_category("Subgraphs")
                .with_capabilities(compiled.capabilities);
            definition.inputs = compiled.inputs.clone();
            definition.outputs = compiled.outputs.clone();
            let factory = compiled
                .plan
                .as_ref()
                .map(|plan| ops::call(subgraph.clone(), Arc::clone(plan)));
            Some(Operation {
                definition,
                factory,
            })
        }
    }
}

/// Checks the cases of a `match` and returns their values in order: the
/// matched type must be one whose values can be listed in a file, every
/// case a value of it, no value twice, and without a default the cases
/// must cover the type.
fn match_cases(
    id: &NodeId,
    operation: &MatchOperation,
    registry: &Registry,
    diags: &mut Vec<Diagnostic>,
) -> Option<Vec<Value>> {
    let ty = &operation.ty;
    if type_problem(registry, ty).is_some() {
        // Reported where the type of the port `value` is checked.
        return None;
    }
    // `Some(n)`: the type has exactly `n` values.
    let size = match ty {
        Type::Named(name) if name == &core_types::BOOL => Some(2),
        Type::Named(name) if name == &core_types::INT || name == &core_types::STRING => None,
        Type::Named(name) => match registry.type_def(name).map(|definition| &definition.kind) {
            Some(TypeKind::Enum { variants, .. }) => Some(variants.len()),
            _ => {
                diags.push(
                    Diagnostic::error(
                        "type-mismatch",
                        format!(
                            "`{ty}` cannot be matched: cases are booleans, integers, strings or the variants of an enumeration"
                        ),
                    )
                    .at_node(id),
                );
                return None;
            }
        },
        _ => {
            diags.push(
                Diagnostic::error(
                    "type-mismatch",
                    format!(
                        "`{ty}` cannot be matched: cases are booleans, integers, strings or the variants of an enumeration"
                    ),
                )
                .at_node(id),
            );
            return None;
        }
    };
    let mut ok = true;
    let mut values: Vec<Value> = Vec::new();
    for (index, case) in operation.cases.iter().enumerate() {
        match registry.value_from_literal(&case.when, ty) {
            Ok(value) => {
                if values
                    .iter()
                    .any(|earlier| earlier.try_eq(&value) == Some(true))
                {
                    ok = false;
                    diags.push(
                        Diagnostic::error(
                            "duplicate-case",
                            format!(
                                "case {index} has the value {}, which an earlier case already has",
                                ops::show(&value)
                            ),
                        )
                        .at_node(id),
                    );
                }
                values.push(value);
            }
            Err(error) => {
                ok = false;
                diags.push(
                    Diagnostic::error("unknown-case", format!("case {index}: {error}")).at_node(id),
                );
            }
        }
    }
    if ok && operation.default.is_none() && size != Some(values.len()) {
        ok = false;
        let missing = match (ty, size) {
            (Type::Named(name), Some(_)) if name != &core_types::BOOL => {
                let variants = match registry.type_def(name).map(|definition| &definition.kind) {
                    Some(TypeKind::Enum { variants, .. }) => variants.as_slice(),
                    _ => &[],
                };
                let absent: Vec<String> = variants
                    .iter()
                    .filter(|variant| {
                        !values.iter().any(|value| {
                            matches!(value, Value::Enum(found) if found.variant() == &variant.id)
                        })
                    })
                    .map(|variant| format!("`{}`", variant.id))
                    .collect();
                format!("no case for {}", absent.join(", "))
            }
            (_, Some(_)) => "`true` and `false` both need a case".to_owned(),
            (_, None) => format!("the cases cannot list every `{ty}`"),
        };
        diags.push(
            Diagnostic::error(
                "match-not-exhaustive",
                format!("{missing}; add the missing cases or a `default`"),
            )
            .at_node(id),
        );
    }
    ok.then_some(values)
}

/// Whether a node of `definition` takes `sources` at the named inputs, by
/// the rules [`compile`] uses: the arguments its type parameters get from
/// them, or `None`. `explicit` holds arguments that were chosen by hand.
///
/// An editor asks this for a node that is not in a graph yet. It says
/// nothing of the other inputs, and a connection may still close a circle.
pub fn takes(
    registry: &Registry,
    definition: &NodeDefinition,
    explicit: &BTreeMap<TypeVarId, Type>,
    sources: &[(&PortId, &Type)],
) -> Option<BTreeMap<TypeVarId, Type>> {
    let mut inference = infer::Inference::default();
    for (var, ty) in explicit {
        let bound = infer::Bound {
            ty: ty.clone(),
            origin: String::new(),
            widenable: false,
        };
        inference.bindings.insert(var.clone(), bound);
    }
    // In the order of the ports, as the compiler goes through them.
    let given = |input: &InputDefinition| {
        let source = sources.iter().find(|(port, _)| **port == input.id)?;
        Some(source.1)
    };
    if sources
        .iter()
        .any(|(port, _)| definition.input(port.as_str()).is_none())
    {
        return None;
    }
    for input in &definition.inputs {
        if let Some(ty) = given(input) {
            inference.unify(registry, &input.id, &input.ty, ty, true);
        }
    }
    if !inference.conflicts.is_empty() || !inference.mismatches.is_empty() {
        return None;
    }
    let chosen = inference.substitution();
    let satisfied = definition.type_params.iter().all(|param| {
        chosen.get(&param.id).is_none_or(|ty| {
            param
                .constraints
                .iter()
                .all(|capability| registry.capabilities(ty).has(*capability))
        })
    });
    let fits = definition.inputs.iter().all(|input| {
        given(input).is_none_or(|ty| {
            let wanted = input.ty.substitute(&chosen);
            !matches!(
                registry.compatibility(ty, &wanted),
                Compatibility::Incompatible
            )
        })
    });
    (satisfied && fits).then_some(chosen)
}

/// The ports of a structured operation, derived from the interfaces of the
/// subgraphs it names. `None` for a node of a registered type and for an
/// operation that names a subgraph which does not exist.
///
/// This is what [`compile`] reports in [`GraphAnalysis::definitions`],
/// except that the capabilities are not worked out here.
pub fn operation_definition(
    subgraphs: &BTreeMap<SubgraphId, Subgraph>,
    variables: &BTreeMap<VariableId, Variable>,
    registry: &Registry,
    kind: &NodeKind,
) -> Option<NodeDefinition> {
    let interfaces: BTreeMap<&SubgraphId, CompiledSubgraph> = kind
        .subgraphs()
        .into_iter()
        .filter_map(|id| subgraphs.get_key_value(id))
        .map(|(id, subgraph)| (id, CompiledSubgraph::interface(subgraph)))
        .collect();
    let anywhere = NodeId::from_static("node");
    operation(
        &anywhere,
        kind,
        registry,
        &interfaces,
        variables,
        &mut Vec::new(),
    )
    .map(|operation| {
        let mut definition = operation.definition;
        crate::interface::arrange(&mut definition, kind, subgraphs);
        definition
    })
}

/// Validates `workflow` against `registry` and builds an execution plan.
///
/// Subgraphs are compiled first, each exactly once and before the graphs
/// that run it; a subgraph that runs itself, directly or through others, is
/// an error.
pub fn compile(workflow: &Workflow, registry: &Registry) -> CompileResult {
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut compiled: BTreeMap<&SubgraphId, CompiledSubgraph> = workflow
        .subgraphs
        .iter()
        .map(|(id, subgraph)| (id, CompiledSubgraph::interface(subgraph)))
        .collect();

    // Which subgraph runs which, and an order with every subgraph after
    // the ones it runs.
    let runs: BTreeMap<&SubgraphId, BTreeSet<&SubgraphId>> = workflow
        .subgraphs
        .iter()
        .map(|(id, subgraph)| {
            let known = subgraph
                .runs()
                .into_iter()
                .filter_map(|other| workflow.subgraphs.get_key_value(other).map(|(key, _)| key))
                .collect();
            (id, known)
        })
        .collect();
    let order = topological_order(&runs);
    if order.len() < runs.len() {
        let cyclic = cycle_members(&runs, &order);
        let names: Vec<String> = cyclic.iter().map(|id| format!("`{id}`")).collect();
        for id in &cyclic {
            diagnostics.push(
                Diagnostic::error(
                    "recursive-subgraph",
                    format!(
                        "subgraphs {} run each other in a circle; a subgraph must not run itself, directly or indirectly",
                        names.join(", ")
                    ),
                )
                .at_subgraph(id),
            );
        }
    }
    let ordered: BTreeSet<&SubgraphId> = order.iter().copied().collect();
    let sequence: Vec<&SubgraphId> = order
        .iter()
        .copied()
        .chain(runs.keys().copied().filter(|id| !ordered.contains(id)))
        .collect();
    let mut analyses: BTreeMap<SubgraphId, GraphAnalysis> = BTreeMap::new();
    for id in sequence {
        let Some(subgraph) = workflow.subgraphs.get(id) else {
            continue;
        };
        let mut result = compile_graph(subgraph.graph(), registry, &compiled, true);
        (result.analysis).present(subgraph.graph(), &workflow.subgraphs);
        diagnostics.extend(
            result
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.at_subgraph(id)),
        );
        if let Some(entry) = compiled.get_mut(id) {
            entry.capabilities = result.capabilities;
            // A subgraph on a circle is never given a plan, so no plan can
            // contain itself.
            entry.plan = result.plan.filter(|_| ordered.contains(id)).map(Arc::new);
        }
        analyses.insert(id.clone(), result.analysis);
    }

    let mut root = compile_graph(workflow.graph(), registry, &compiled, false);
    (root.analysis).present(workflow.graph(), &workflow.subgraphs);
    diagnostics.splice(0..0, root.diagnostics);
    // Say what is missing for every node of an unregistered type.
    for diagnostic in &mut diagnostics {
        if diagnostic.code != "unknown-node-type" {
            continue;
        }
        let nodes = match &diagnostic.location.subgraph {
            Some(id) => workflow.subgraphs.get(id).map(|s| &s.nodes),
            None => Some(&workflow.nodes),
        };
        let ty = diagnostic
            .location
            .node
            .as_ref()
            .and_then(|node| nodes?.get(node))
            .and_then(|instance| match &instance.kind {
                NodeKind::Node { ty, .. } => Some(ty),
                _ => None,
            });
        if let Some(ty) = ty {
            let location = std::mem::take(&mut diagnostic.location);
            *diagnostic = crate::requirements::missing_node_type(workflow, registry, ty);
            diagnostic.location = location;
        }
    }
    let failed = diagnostics.iter().any(Diagnostic::is_error);
    CompileResult {
        plan: root.plan.filter(|_| !failed),
        diagnostics,
        node_types: root.analysis.node_types,
        variable_expressions: root.analysis.variable_expressions,
        definitions: root.analysis.definitions,
        bodies: root.analysis.bodies,
        body_choices: root.analysis.body_choices,
        interface: root.analysis.interface,
        subgraphs: analyses,
    }
}

struct GraphResult {
    plan: Option<Plan>,
    diagnostics: Vec<Diagnostic>,
    analysis: GraphAnalysis,
    capabilities: Capabilities,
}

/// Validates one graph and lowers it. `subgraphs` holds what is known of
/// every subgraph: always its interface, and its plan once it compiled.
fn compile_graph(
    workflow: Graph<'_>,
    registry: &Registry,
    subgraphs: &BTreeMap<&SubgraphId, CompiledSubgraph>,
    in_subgraph: bool,
) -> GraphResult {
    let mut diags: Vec<Diagnostic> = Vec::new();

    // Workflow inputs.
    let mut plan_inputs = Vec::new();
    let mut input_index: BTreeMap<&InterfaceId, usize> = BTreeMap::new();
    for (id, decl) in workflow.inputs {
        let mut default = None;
        if let Some(problem) = type_problem(registry, &decl.ty) {
            diags.push(problem.at_interface(id));
        } else if let Some(literal) = &decl.default {
            match registry.value_from_literal(literal, &decl.ty) {
                Ok(value) => default = Some(value),
                Err(e) => diags.push(
                    Diagnostic::error("type-mismatch", format!("default value: {e}"))
                        .at_interface(id),
                ),
            }
        } else {
            default = registry.default_value(&decl.ty);
        }
        input_index.insert(id, plan_inputs.len());
        plan_inputs.push(PlanInput {
            id: id.clone(),
            ty: decl.ty.clone(),
            check: registry.value_check(&decl.ty),
            default,
        });
    }

    let parsed = parse_expressions(workflow);
    let variables = declare_variables(workflow, registry, &parsed, in_subgraph, &mut diags);
    let variable_index: BTreeMap<&VariableId, usize> = variables
        .iter()
        .enumerate()
        .map(|(position, variable)| (variable.id, position))
        .collect();

    // Node definitions.
    let mut defs: BTreeMap<&NodeId, Def<'_>> = BTreeMap::new();
    let mut definitions: BTreeMap<NodeId, NodeDefinition> = BTreeMap::new();
    let bodies: BTreeMap<NodeId, Vec<OperationBody>> = workflow
        .nodes
        .iter()
        .filter(|(_, instance)| instance.node_type().is_none())
        .map(|(id, instance)| {
            let bodies = instance
                .kind
                .bodies()
                .into_iter()
                .zip(instance.kind.body_cases())
                .map(|((role, subgraph), case)| OperationBody {
                    role,
                    subgraph: subgraph.clone(),
                    case: case.cloned(),
                })
                .collect();
            (id.clone(), bodies)
        })
        .collect();
    let body_choices: BTreeMap<NodeId, BodyChoices> = workflow
        .nodes
        .iter()
        .filter_map(|(id, instance)| Some((id.clone(), instance.kind.body_choices()?)))
        .collect();
    for (id, instance) in workflow.nodes {
        let NodeKind::Node {
            ty, type_version, ..
        } = &instance.kind
        else {
            if let Some(operation) = operation(
                id,
                &instance.kind,
                registry,
                subgraphs,
                workflow.variables,
                &mut diags,
            ) {
                definitions.insert(id.clone(), operation.definition.clone());
                defs.insert(id, Def::Operation(Box::new(operation)));
            }
            continue;
        };
        match registry.node(ty) {
            Some(registered) => {
                let current = registered.definition.version;
                if *type_version != current {
                    diags.push(
                        Diagnostic::warning(
                            "node-version-mismatch",
                            format!(
                                "authored against version {type_version} of `{ty}`, but version {current} is registered"
                            ),
                        )
                        .at_node(id),
                    );
                }
                defs.insert(id, Def::Registered(registered));
            }
            None => diags.push(
                Diagnostic::error(
                    "unknown-node-type",
                    format!("node type `{ty}` is not registered"),
                )
                .at_node(id),
            ),
        }
    }
    let capabilities = defs
        .values()
        .map(|def| def.definition().capabilities)
        .fold(Capabilities::PURE, union);

    // Dependency edges and a deterministic topological order (Kahn's
    // algorithm, ties broken by id). A node that reads a variable depends
    // on every node the variable is computed from.
    let mut deps: BTreeMap<&NodeId, BTreeSet<&NodeId>> = BTreeMap::new();
    for (id, instance) in workflow.nodes {
        let node_deps = deps.entry(id).or_default();
        for other in &instance.after {
            match workflow.nodes.get_key_value(other) {
                Some((key, _)) => {
                    node_deps.insert(key);
                }
                None => diags.push(
                    Diagnostic::error(
                        "unknown-predecessor",
                        format!("ordered after node `{other}`, which does not exist"),
                    )
                    .at_node(id),
                ),
            }
        }
        for binding in instance.inputs.values() {
            let read = parsed_dependencies(binding, &parsed);
            for node in &read.nodes {
                if let Some((key, _)) = workflow.nodes.get_key_value(node) {
                    node_deps.insert(key);
                }
            }
            for variable in &read.variables {
                if let Some(&position) = variable_index.get(variable) {
                    node_deps.extend(variables[position].node_deps.iter().copied());
                }
            }
        }
    }
    let order = topological_order(&deps);
    if order.len() < workflow.nodes.len() {
        let cyclic = cycle_members(&deps, &order);
        let names: Vec<String> = cyclic.iter().map(|id| format!("`{id}`")).collect();
        let mut diagnostic = Diagnostic::error(
            "cycle",
            format!(
                "dependency cycle involving nodes {}; dataflow graphs must be acyclic",
                names.join(", ")
            ),
        );
        if let Some(first) = cyclic.first() {
            diagnostic = diagnostic.at_node(first);
        }
        diags.push(diagnostic);
    }

    // Types and bindings, sources before their consumers. Nodes on or
    // behind a cycle come last and are checked as far as their sources
    // are typed.
    let mut node_types: BTreeMap<NodeId, NodeTypes> = BTreeMap::new();
    let mut resolved: BTreeMap<&NodeId, Vec<ResolvedInput>> = BTreeMap::new();
    let ordered: BTreeSet<&NodeId> = order.iter().copied().collect();
    let sequence: Vec<&NodeId> = order
        .iter()
        .copied()
        .chain(workflow.nodes.keys().filter(|id| !ordered.contains(id)))
        .collect();
    for id in sequence {
        let (Some(def), Some(instance)) = (defs.get(id), workflow.nodes.get(id)) else {
            continue;
        };
        let context = NodeContext {
            workflow,
            registry,
            defs: &defs,
            input_index: &input_index,
            plan_inputs: &plan_inputs,
            variables: &variables,
            variable_index: &variable_index,
            node_types: &node_types,
            parsed: &parsed,
        };
        let (types, inputs) = context.resolve(id, instance, def.definition(), &mut diags);
        node_types.insert(id.clone(), types);
        resolved.insert(id, inputs);
    }

    // Sources of execution variables, now that every node is typed.
    let mut variable_expressions: BTreeMap<VariableId, Type> = BTreeMap::new();
    let mut variable_sources: Vec<Option<(Resolved, Option<Conversion>)>> =
        Vec::with_capacity(variables.len());
    for variable in &variables {
        let mut entry = None;
        if let (true, Some(binding)) = (variable.usable, &variable.decl.source) {
            let context = NodeContext {
                workflow,
                registry,
                defs: &defs,
                input_index: &input_index,
                plan_inputs: &plan_inputs,
                variables: &variables,
                variable_index: &variable_index,
                node_types: &node_types,
                parsed: &parsed,
            };
            let expected = &variable.decl.ty;
            let sourced = context.sourced(binding, Some(expected));
            if let (Binding::Expression(_), Sourced::Typed(_, ty)) = (binding, &sourced) {
                variable_expressions.insert(variable.id.clone(), ty.clone());
            }
            let outcome = match sourced {
                Sourced::Literal(literal) => registry
                    .value_from_literal(&literal, expected)
                    .map(|value| (Resolved::Const(value), None))
                    .map_err(|e| {
                        vec![Diagnostic::error("type-mismatch", format!("constant: {e}"))]
                    }),
                Sourced::Typed(resolved, ty) => convertible(registry, &ty, expected)
                    .map(|conversion| (resolved, conversion))
                    .map_err(|diagnostic| vec![*diagnostic]),
                Sourced::Invalid(diagnostic) => Err(vec![diagnostic]),
                Sourced::Rejected(diagnostics) => Err(diagnostics),
                Sourced::Missing | Sourced::Unknown => Err(Vec::new()),
            };
            match outcome {
                Ok(source) => entry = Some(source),
                Err(problems) => diags.extend(
                    problems
                        .into_iter()
                        .map(|problem| problem.at_variable(variable.id)),
                ),
            }
        }
        variable_sources.push(entry);
    }

    // Published outputs.
    let mut output_bindings: Vec<(&InterfaceId, Option<Conversion>)> = Vec::new();
    for (id, decl) in workflow.outputs {
        let located = |d: Diagnostic| d.at_interface(id);
        if let Some(problem) = type_problem(registry, &decl.ty) {
            diags.push(located(problem));
            continue;
        }
        let source = &decl.source;
        if !workflow.nodes.contains_key(&source.node) {
            diags.push(located(Diagnostic::error(
                "unknown-source-node",
                format!(
                    "published from node `{}`, which does not exist",
                    source.node
                ),
            )));
            continue;
        }
        let Some(registered) = defs.get(&source.node) else {
            continue;
        };
        if registered
            .definition()
            .output(source.port.as_str())
            .is_none()
        {
            diags.push(located(Diagnostic::error(
                "unknown-output-port",
                format!(
                    "node `{}` has no output port `{}`",
                    source.node, source.port
                ),
            )));
            continue;
        }
        // An unresolved output type has been reported at its node.
        let Some(ty) = node_types
            .get(&source.node)
            .and_then(|types| types.outputs.get(&source.port))
        else {
            continue;
        };
        match convertible(registry, ty, &decl.ty) {
            Ok(conversion) => output_bindings.push((id, conversion)),
            Err(diagnostic) => diags.push(located(*diagnostic)),
        }
    }

    if diags.iter().any(Diagnostic::is_error) {
        return GraphResult {
            plan: None,
            diagnostics: diags,
            analysis: GraphAnalysis {
                node_types,
                variable_expressions,
                definitions,
                bodies: bodies.clone(),
                body_choices: body_choices.clone(),
                interface: Interface::default(),
            },
            capabilities,
        };
    }

    if defs.values().any(|def| def.factory().is_none()) {
        // A subgraph run from here has errors, reported there.
        return GraphResult {
            plan: None,
            diagnostics: diags,
            analysis: GraphAnalysis {
                node_types,
                variable_expressions,
                definitions,
                bodies: bodies.clone(),
                body_choices: body_choices.clone(),
                interface: Interface::default(),
            },
            capabilities,
        };
    }

    // Lowering. Every lookup below is guaranteed by the checks above; a miss
    // is reported as an internal diagnostic rather than a panic.
    let mut internal = |what: &str| {
        diags.push(Diagnostic::error(
            "internal",
            format!("compiler invariant violated: {what}"),
        ));
    };
    let step_index: BTreeMap<&NodeId, usize> =
        order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut slots: BTreeMap<(&NodeId, &PortId), usize> = BTreeMap::new();
    let mut slot_count = 0usize;
    let mut steps: Vec<Step> = Vec::with_capacity(order.len());
    // Per state variable: the steps that read (`false`) or write (`true`) it.
    let mut accesses: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    // The steps whose node has effects outside the run.
    let mut effects: Vec<usize> = Vec::new();
    let mut incomplete = false;
    for id in &order {
        let (Some(def), Some(node_inputs), Some(types)) =
            (defs.get(id), resolved.remove(id), node_types.get(*id))
        else {
            internal("node without definition in plan order");
            continue;
        };
        let definition = def.definition();
        let Some(factory) = def.factory() else {
            // A subgraph the node runs has errors, reported there.
            incomplete = true;
            continue;
        };
        let mut step_deps = BTreeSet::new();
        if let Some(instance) = workflow.nodes.get(*id) {
            for other in &instance.after {
                match step_index.get(other) {
                    Some(&step) => {
                        step_deps.insert(step);
                    }
                    None => internal("ordered after a node that is not scheduled"),
                }
            }
        }
        let mut inputs = Vec::with_capacity(node_inputs.len());
        let mut touched = BTreeSet::new();
        for input in node_inputs {
            let Some(source) = lower_source(
                input.source,
                &slots,
                &step_index,
                &variables,
                &mut step_deps,
            ) else {
                internal("connection to a node that is not scheduled earlier");
                continue;
            };
            read_variables(&source, &mut touched);
            inputs.push(StepInput {
                port: input.port,
                source,
                conversion: input.conversion,
                constant: OnceLock::new(),
            });
        }
        let this = steps.len();
        if definition.capabilities.side_effects {
            effects.push(this);
        }
        for variable in touched {
            if variables[variable].decl.scope == VariableScope::State {
                accesses.entry(variable).or_default().push((this, false));
            }
        }
        let writes = match workflow.nodes.get(*id).map(|instance| &instance.kind) {
            Some(NodeKind::Set { variable }) => variable_index.get(variable).copied(),
            _ => None,
        };
        if let Some(variable) = writes {
            accesses.entry(variable).or_default().push((this, true));
        }
        let mut outputs = Vec::with_capacity(definition.outputs.len());
        let mut output_types = Vec::with_capacity(definition.outputs.len());
        for output in &definition.outputs {
            let Some(ty) = types.outputs.get(&output.id) else {
                internal("output port without a resolved type");
                continue;
            };
            slots.insert((id, &output.id), slot_count);
            outputs.push(StepOutput {
                port: output.id.clone(),
                ty: ty.clone(),
                check: registry.value_check(ty),
                slot: slot_count,
                diagnostic: output.diagnostic,
            });
            output_types.push((output.id.clone(), ty.clone()));
            slot_count += 1;
        }
        steps.push(Step {
            node: (*id).clone(),
            node_type: definition.id.clone(),
            factory,
            inputs,
            outputs,
            output_types,
            waits: step_deps.iter().copied().collect(),
            dependents: Vec::new(),
            deps: step_deps.into_iter().collect(),
            writes,
            bodies: workflow
                .nodes
                .get(*id)
                .into_iter()
                .flat_map(|instance| instance.kind.bodies())
                .filter_map(|(role, subgraph)| {
                    Some(StepBody {
                        role,
                        subgraph: subgraph.clone(),
                        plan: Arc::clone(subgraphs.get(subgraph)?.plan.as_ref()?),
                    })
                })
                .collect(),
            times: match workflow.nodes.get(*id).map(|instance| &instance.kind) {
                Some(NodeKind::ForEach(operation)) => operation.max_iterations,
                Some(NodeKind::Repeat(operation)) => operation.max_iterations,
                Some(NodeKind::Try(operation)) => u64::from(operation.attempts),
                _ => 0,
            },
            loops: workflow.nodes.get(*id).and_then(|instance| {
                let (_, subgraph) = instance.kind.bodies().into_iter().next()?;
                let body = subgraphs.get(subgraph)?.plan.as_ref();
                LoopFacts::of(&instance.kind, definition.capabilities, body)
            }),
            capabilities: definition.capabilities,
            settings: match workflow.nodes.get(*id) {
                Some(instance) if !matches!(instance.kind, NodeKind::Node { .. }) => {
                    ov_core::serde_json::to_string(instance).unwrap_or_default()
                }
                _ => String::new(),
            },
            identity: OnceLock::new(),
            required_diagnostics: None,
        });
    }
    let mut state_problems = Vec::new();
    check_state_order(&steps, &accesses, &variables, &mut state_problems);
    check_effect_order(&steps, &effects, &mut state_problems);

    let mut outputs = Vec::with_capacity(output_bindings.len());
    for (id, conversion) in output_bindings {
        let Some(decl) = workflow.outputs.get(id) else {
            continue;
        };
        match (
            slots.get(&(&decl.source.node, &decl.source.port)),
            step_index.get(&decl.source.node),
        ) {
            (Some(&slot), Some(&step)) => outputs.push(PlanOutput {
                id: id.clone(),
                unit: decl.unit.clone(),
                slot,
                step,
                conversion,
            }),
            _ => internal("published output without a producing step"),
        }
    }

    let mut plan_variables = Vec::with_capacity(variables.len());
    for (variable, source) in variables.iter().zip(variable_sources) {
        let kind = match (variable.decl.scope, source) {
            (VariableScope::Constant, _) => VariableKind::Constant,
            (VariableScope::Configuration, _) => VariableKind::Configuration {
                default: variable.value.clone(),
            },
            (VariableScope::Execution, Some((resolved, conversion))) => {
                // Readers carry the step dependencies; the variable itself
                // is evaluated on demand.
                let mut unused = BTreeSet::new();
                match lower_source(resolved, &slots, &step_index, &variables, &mut unused) {
                    Some(source) => VariableKind::Computed { source, conversion },
                    None => {
                        internal("variable source that is not scheduled");
                        continue;
                    }
                }
            }
            (VariableScope::Execution, None) => {
                internal("execution variable without a resolved source");
                continue;
            }
            (VariableScope::State, _) => VariableKind::State {
                initial: variable.value.clone(),
            },
        };
        plan_variables.push(PlanVariable {
            id: variable.id.clone(),
            ty: variable.decl.ty.clone(),
            check: registry.value_check(&variable.decl.ty),
            kind,
            reads: variable.reads.iter().copied().collect(),
        });
    }

    require_consumed_diagnostics(&mut steps, &outputs, &plan_variables);
    let branches = order_steps(&mut steps);

    diags.extend(state_problems);
    if diags.iter().any(Diagnostic::is_error) {
        return GraphResult {
            plan: None,
            diagnostics: diags,
            analysis: GraphAnalysis {
                node_types,
                variable_expressions,
                definitions,
                bodies: bodies.clone(),
                body_choices: body_choices.clone(),
                interface: Interface::default(),
            },
            capabilities,
        };
    }
    let costs = steps.iter().map(|_| Default::default()).collect();
    let mut uses = vec![1usize; steps.len()];
    for step in &steps {
        for dep in &step.deps {
            uses[*dep] += 1;
        }
    }
    for output in &outputs {
        uses[output.step] = usize::MAX;
    }
    GraphResult {
        plan: (!incomplete).then_some(Plan {
            steps,
            slot_count,
            inputs: plan_inputs,
            outputs,
            variables: plan_variables,
            overlays: registry.overlay_resolver(),
            structures: registry.structure_defaults(),
            backends: registry.inference_backends(),
            uses,
            branches,
            costs,
            made_with: made_with(registry),
            identity: OnceLock::new(),
            most: OnceLock::new(),
        }),
        diagnostics: diags,
        analysis: GraphAnalysis {
            node_types,
            variable_expressions,
            definitions,
            bodies: bodies.clone(),
            body_choices: body_choices.clone(),
            interface: Interface::default(),
        },
        capabilities,
    }
}

/// The engine and every extension with its version, and the backends: what a
/// result depends on beside the workflow and its inputs.
fn made_with(registry: &Registry) -> Arc<str> {
    let mut text = format!("engine {}", env!("CARGO_PKG_VERSION"));
    for extension in registry.extensions() {
        text.push_str(&format!("; {} {}", extension.id, extension.version));
    }
    for backend in registry.inference_backends().iter() {
        let description = &backend.description;
        text.push_str(&format!("; {} {}", description.id, description.version));
    }
    text.into()
}

/// Completes [`Step::waits`] by the order effects need, and fills
/// [`Step::dependents`]. Returns whether steps can be ready at the same time.
///
/// A node with effects may change what a node that depends on the world
/// outside sees, though nothing in the workflow says so. Such steps keep the
/// order of the plan among each other; steps that only look do not wait for
/// each other.
fn order_steps(steps: &mut [Step]) -> bool {
    let mut last_effect: Option<usize> = None;
    let mut looked_since: Vec<usize> = Vec::new();
    for (index, step) in steps.iter_mut().enumerate() {
        let capabilities = step.capabilities;
        let looks = !capabilities.deterministic;
        let mut more: Vec<usize> = Vec::new();
        if capabilities.side_effects || looks {
            more.extend(last_effect);
        }
        if capabilities.side_effects {
            more.append(&mut looked_since);
            last_effect = Some(index);
        } else if looks {
            looked_since.push(index);
        }
        let waits = &mut step.waits;
        waits.extend(more);
        waits.sort_unstable();
        waits.dedup();
    }
    let mut depth = vec![0usize; steps.len()];
    let mut width: BTreeMap<usize, usize> = BTreeMap::new();
    for index in 0..steps.len() {
        for earlier in steps[index].waits.clone() {
            depth[index] = depth[index].max(depth[earlier] + 1);
            steps[earlier].dependents.push(index);
        }
        *width.entry(depth[index]).or_default() += 1;
    }
    width.values().any(|steps| *steps > 1)
}

/// Raises each step's [`Step::required_diagnostics`] to the level of the
/// diagnostic outputs something in this graph reads: inputs of later steps
/// (a structured operation's inputs feed its subgraphs), expressions,
/// computed variables and published outputs. A subgraph is its own graph:
/// what it publishes is read by the operation that runs it.
fn require_consumed_diagnostics(
    steps: &mut [Step],
    outputs: &[PlanOutput],
    variables: &[PlanVariable],
) {
    fn slots_of(source: &Source, into: &mut BTreeSet<usize>) {
        match source {
            Source::Slot(slot) => {
                into.insert(*slot);
            }
            Source::Expression(expression) => {
                for reference in expression.compiled.references() {
                    slots_of(reference, into);
                }
            }
            Source::Const(_) | Source::WorkflowInput(_) | Source::Variable(_) => {}
        }
    }
    let mut read = BTreeSet::new();
    for step in steps.iter() {
        for input in &step.inputs {
            slots_of(&input.source, &mut read);
        }
    }
    for output in outputs {
        read.insert(output.slot);
    }
    for variable in variables {
        if let VariableKind::Computed { source, .. } = &variable.kind {
            slots_of(source, &mut read);
        }
    }
    for step in steps.iter_mut() {
        step.required_diagnostics = step
            .outputs
            .iter()
            .filter(|output| read.contains(&output.slot))
            .filter_map(|output| output.diagnostic)
            .max();
    }
}

/// Turns a checked source into its plan form, adding the steps that must
/// have succeeded before it can be read to `deps`. `None` if the source is
/// not scheduled, which the checks before lowering rule out.
/// The variables a lowered source reads, inside expressions too.
fn read_variables(source: &Source, into: &mut BTreeSet<usize>) {
    match source {
        Source::Variable(index) => {
            into.insert(*index);
        }
        Source::Expression(expression) => {
            for reference in expression.compiled.references() {
                read_variables(reference, into);
            }
        }
        Source::Const(_) | Source::Slot(_) | Source::WorkflowInput(_) => {}
    }
}

/// Everything each step runs after, directly or not. Steps are in
/// dependency order, so one pass suffices.
fn ancestors(steps: &[Step]) -> Vec<BTreeSet<usize>> {
    let mut before: Vec<BTreeSet<usize>> = Vec::with_capacity(steps.len());
    for step in steps {
        let mut all = BTreeSet::new();
        for dep in &step.deps {
            all.insert(*dep);
            if let Some(earlier) = before.get(*dep) {
                all.extend(earlier.iter().copied());
            }
        }
        before.push(all);
    }
    before
}

/// Warns about nodes with effects whose order the graph does not state.
///
/// The engine runs them in a fixed order all the same (the order of the
/// plan), so a run is reproducible; but nothing in the workflow says that
/// this order is the intended one, and an unrelated edit may change it.
fn check_effect_order(steps: &[Step], effects: &[usize], diags: &mut Vec<Diagnostic>) {
    if effects.len() < 2 {
        return;
    }
    let before = ancestors(steps);
    for (position, later) in effects.iter().enumerate() {
        let unordered: Vec<String> = effects[..position]
            .iter()
            .filter(|earlier| !before[*later].contains(earlier))
            .map(|earlier| format!("`{}`", steps[*earlier].node))
            .collect();
        if unordered.is_empty() {
            continue;
        }
        diags.push(
            Diagnostic::warning(
                "unordered-effects",
                format!(
                    "this node has effects, and so does {}; they run before it, but nothing in the workflow says so: connect them or order this node `after` them",
                    unordered.join(", ")
                ),
            )
            .at_node(&steps[*later].node),
        );
    }
}

/// Rejects a graph in which what a node sees of a state variable would
/// depend on the order the engine happens to run nodes in.
///
/// `accesses` lists, per state variable, the steps that read (`false`) or
/// write (`true`) it, in execution order. Every write must be ordered, by
/// dependencies of the graph, against every other access; and a variable
/// without an initial value must have been written before it is read.
fn check_state_order(
    steps: &[Step],
    accesses: &BTreeMap<usize, Vec<(usize, bool)>>,
    variables: &[DeclaredVariable<'_>],
    diags: &mut Vec<Diagnostic>,
) {
    if accesses.is_empty() {
        return;
    }
    let before = ancestors(steps);
    for (variable, touched) in accesses {
        let declared = &variables[*variable];
        let mut reported: BTreeSet<(usize, usize)> = BTreeSet::new();
        for (position, (later, later_writes)) in touched.iter().enumerate() {
            for (earlier, earlier_writes) in &touched[..position] {
                if earlier == later || !(*earlier_writes || *later_writes) {
                    continue;
                }
                // A node that reads and writes is listed twice; one report
                // per pair of nodes.
                if !before[*later].contains(earlier) && reported.insert((*earlier, *later)) {
                    let writes = |step: usize| {
                        touched
                            .iter()
                            .any(|(other, writes)| *other == step && *writes)
                    };
                    let (earlier_writes, later_writes) = (&writes(*earlier), &writes(*later));
                    let verb = |writes: bool| if writes { "writes" } else { "reads" };
                    diags.push(
                        Diagnostic::error(
                            "ambiguous-state-access",
                            format!(
                                "node `{}` {} the state variable `{}` and node `{}` {} it, but nothing orders them: connect them or order one `after` the other",
                                steps[*later].node,
                                verb(*later_writes),
                                declared.id,
                                steps[*earlier].node,
                                verb(*earlier_writes),
                            ),
                        )
                        .at_node(&steps[*later].node),
                    );
                }
            }
            let reads = touched
                .iter()
                .filter(|(step, writes)| step == later && !writes)
                .count()
                > 0;
            if reads
                && !*later_writes
                && declared.value.is_none()
                && !touched
                    .iter()
                    .any(|(step, writes)| *writes && before[*later].contains(step))
            {
                diags.push(
                    Diagnostic::error(
                        "state-read-before-write",
                        format!(
                            "node `{}` reads the state variable `{}`, which has no initial value and has not been written before",
                            steps[*later].node, declared.id
                        ),
                    )
                    .at_node(&steps[*later].node),
                );
            }
        }
    }
}

fn lower_source(
    resolved: Resolved,
    slots: &BTreeMap<(&NodeId, &PortId), usize>,
    step_index: &BTreeMap<&NodeId, usize>,
    variables: &[DeclaredVariable<'_>],
    deps: &mut BTreeSet<usize>,
) -> Option<Source> {
    Some(match resolved {
        Resolved::Const(value) => Source::Const(value),
        Resolved::Input(index) => Source::WorkflowInput(index),
        Resolved::Node(node, port) => {
            let slot = *slots.get(&(&node, &port))?;
            deps.insert(*step_index.get(&node)?);
            Source::Slot(slot)
        }
        Resolved::Variable(index) => {
            for node in &variables.get(index)?.node_deps {
                deps.insert(*step_index.get(node)?);
            }
            Source::Variable(index)
        }
        Resolved::Expression(compiled, text) => {
            let compiled = compiled.map_references(|reference| {
                lower_source(reference, slots, step_index, variables, deps)
            })?;
            Source::Expression(Box::new(PlanExpression { compiled, text }))
        }
    })
}

struct NodeContext<'a> {
    workflow: Graph<'a>,
    registry: &'a Registry,
    defs: &'a BTreeMap<&'a NodeId, Def<'a>>,
    input_index: &'a BTreeMap<&'a InterfaceId, usize>,
    plan_inputs: &'a [PlanInput],
    variables: &'a [DeclaredVariable<'a>],
    variable_index: &'a BTreeMap<&'a VariableId, usize>,
    node_types: &'a BTreeMap<NodeId, NodeTypes>,
    parsed: &'a Parsed<'a>,
}

impl Scope<Resolved> for NodeContext<'_> {
    fn variable(&self, name: &str) -> Result<(Resolved, Type), Missing> {
        match VariableId::new(name) {
            Ok(id) => self.referenced(&Binding::Variable(id)),
            Err(_) => Err(Missing::Unknown {
                kind: ErrorKind::UnknownVariable,
                message: format!("variable `{name}` is not declared"),
            }),
        }
    }

    fn input(&self, name: &str) -> Result<(Resolved, Type), Missing> {
        match InterfaceId::new(name) {
            Ok(id) => self.referenced(&Binding::Input(id)),
            Err(_) => Err(Missing::Unknown {
                kind: ErrorKind::UnknownInput,
                message: format!("workflow input `{name}` is not declared"),
            }),
        }
    }

    fn output(&self, node: &str, port: &str) -> Result<(Resolved, Type), Missing> {
        let unknown_node = || Missing::Unknown {
            kind: ErrorKind::UnknownNode,
            message: format!("node `{node}` does not exist"),
        };
        let node_id = NodeId::new(node).map_err(|_| unknown_node())?;
        if !self.workflow.nodes.contains_key(&node_id) {
            return Err(unknown_node());
        }
        let port_id = PortId::new(port).map_err(|_| Missing::Unknown {
            kind: ErrorKind::UnknownPort,
            message: format!("node `{node}` has no output port `{port}`"),
        })?;
        self.referenced(&Binding::Connection {
            node: node_id,
            port: port_id,
        })
    }
}

impl NodeContext<'_> {
    /// Finds where an input gets its value and what type that source has.
    /// `hint` is the port's type as far as it is known before inference.
    fn source(
        &self,
        instance: &NodeInstance,
        input: &InputDefinition,
        hint: Option<&Type>,
    ) -> Sourced {
        match instance.inputs.get(&input.id) {
            None => match &input.default {
                Some(literal) => Sourced::Literal(literal.clone()),
                None => Sourced::Missing,
            },
            Some(binding) => self.sourced(binding, hint),
        }
    }

    /// What a name in an expression refers to.
    fn referenced(&self, binding: &Binding) -> Result<(Resolved, Type), Missing> {
        match self.sourced(binding, None) {
            Sourced::Typed(resolved, ty) => Ok((resolved, ty)),
            Sourced::Invalid(diagnostic) => Err(Missing::Unknown {
                kind: match diagnostic.code {
                    "unknown-variable" => ErrorKind::UnknownVariable,
                    "unknown-workflow-input" => ErrorKind::UnknownInput,
                    "unknown-output-port" => ErrorKind::UnknownPort,
                    _ => ErrorKind::UnknownNode,
                },
                message: diagnostic.message,
            }),
            // Reported where the problem is.
            _ => Err(Missing::Unavailable),
        }
    }

    /// Type-checks an expression. One that reads nothing that can change
    /// between runs is evaluated here, once.
    fn expression(&self, text: &str, hint: Option<&Type>) -> Sourced {
        let expr = match self.parsed.get(text) {
            Some(Ok(expr)) => expr,
            Some(Err(error)) => {
                return Sourced::Rejected(vec![expression_diagnostic(error.clone())]);
            }
            None => {
                return Sourced::Invalid(Diagnostic::error(
                    "internal",
                    "compiler invariant violated: expression was not parsed",
                ));
            }
        };
        match ov_expr::check(expr, self, self.registry, hint) {
            Checked::Errors(errors) => {
                Sourced::Rejected(errors.into_iter().map(expression_diagnostic).collect())
            }
            Checked::Unavailable => Sourced::Unknown,
            Checked::Ok(compiled) => {
                let ty = compiled.ty().clone();
                let constant = compiled
                    .references()
                    .iter()
                    .all(|reference| matches!(reference, Resolved::Const(_)));
                if !constant {
                    return Sourced::Typed(
                        Resolved::Expression(Box::new(compiled), Arc::from(text)),
                        ty,
                    );
                }
                let folded = compiled.evaluate(&mut |reference: &Resolved| match reference {
                    Resolved::Const(value) => Ok(value.clone()),
                    _ => Err("not a constant".to_owned()),
                });
                match folded {
                    Ok(value) => Sourced::Typed(Resolved::Const(value), ty),
                    Err(error) => {
                        let diagnostic = Diagnostic::error(
                            "expression-evaluation",
                            format!("the expression always fails: {}", error.message),
                        );
                        Sourced::Rejected(vec![match error.span {
                            Some(span) => diagnostic.at_span(span),
                            None => diagnostic,
                        }])
                    }
                }
            }
        }
    }

    /// The source a binding names and the type it provides. `hint` is the
    /// type expected of an expression, if it is known.
    fn sourced(&self, binding: &Binding, hint: Option<&Type>) -> Sourced {
        match binding {
            Binding::Expression(text) => self.expression(text, hint),
            Binding::Const(literal) => Sourced::Literal(literal.clone()),
            Binding::Connection { node, port } => {
                if !self.workflow.nodes.contains_key(node) {
                    return Sourced::Invalid(Diagnostic::error(
                        "unknown-source-node",
                        format!("connected to node `{node}`, which does not exist"),
                    ));
                }
                // The source node's type is unknown; already reported.
                let Some(source) = self.defs.get(node) else {
                    return Sourced::Unknown;
                };
                if source.definition().output(port.as_str()).is_none() {
                    return Sourced::Invalid(Diagnostic::error(
                        "unknown-output-port",
                        format!("node `{node}` has no output port `{port}`"),
                    ));
                }
                match self
                    .node_types
                    .get(node)
                    .and_then(|types| types.outputs.get(port))
                {
                    Some(ty) => {
                        Sourced::Typed(Resolved::Node(node.clone(), port.clone()), ty.clone())
                    }
                    // Unresolved at the source, or the source is on a cycle.
                    None => Sourced::Unknown,
                }
            }
            Binding::Input(interface) => match self.input_index.get(interface) {
                Some(&index) => {
                    Sourced::Typed(Resolved::Input(index), self.plan_inputs[index].ty.clone())
                }
                None => Sourced::Invalid(Diagnostic::error(
                    "unknown-workflow-input",
                    format!("workflow input `{interface}` is not declared"),
                )),
            },
            Binding::Variable(variable) => match self.variable_index.get(variable) {
                None => Sourced::Invalid(Diagnostic::error(
                    "unknown-variable",
                    format!("variable `{variable}` is not declared"),
                )),
                Some(&index) => {
                    let declared = &self.variables[index];
                    // Reported at the variable.
                    if !declared.usable {
                        return Sourced::Unknown;
                    }
                    let ty = declared.decl.ty.clone();
                    match (declared.decl.scope, &declared.value) {
                        (VariableScope::Constant, Some(value)) => {
                            Sourced::Typed(Resolved::Const(value.clone()), ty)
                        }
                        _ => Sourced::Typed(Resolved::Variable(index), ty),
                    }
                }
            },
        }
    }

    /// Resolves the type parameters of one node instance, then checks every
    /// input binding against the resolved port types.
    fn resolve(
        &self,
        id: &NodeId,
        instance: &NodeInstance,
        definition: &NodeDefinition,
        diags: &mut Vec<Diagnostic>,
    ) -> (NodeTypes, Vec<ResolvedInput>) {
        let registry = self.registry;
        let no_type_args = BTreeMap::new();
        let type_args = instance.type_args().unwrap_or(&no_type_args);
        for port in instance.inputs.keys() {
            if definition.input(port.as_str()).is_none() {
                diags.push(
                    Diagnostic::error(
                        "unknown-input-port",
                        format!("the node has no input port `{port}`"),
                    )
                    .at_node(id)
                    .at_port(port),
                );
            }
        }

        // Explicit type arguments.
        let mut inference = infer::Inference::default();
        for (var, ty) in type_args {
            if !definition.type_params.iter().any(|param| &param.id == var) {
                diags.push(
                    Diagnostic::error(
                        "unknown-type-parameter",
                        format!(
                            "node type `{}` has no type parameter `{var}`",
                            definition.id
                        ),
                    )
                    .at_node(id),
                );
            } else if let Some(problem) = type_problem(registry, ty) {
                diags.push(problem.at_node(id));
            } else {
                inference.bindings.insert(
                    var.clone(),
                    infer::Bound {
                        ty: ty.clone(),
                        origin: "chosen explicitly".into(),
                        widenable: false,
                    },
                );
            }
        }

        // An expression is checked against the type of its port where that
        // does not depend on the expression itself.
        let explicit = inference.substitution();
        let sources: Vec<(&InputDefinition, Sourced)> = definition
            .inputs
            .iter()
            .map(|input| {
                let hint = input.ty.substitute(&explicit);
                let hint = hint.is_concrete().then_some(&hint);
                (input, self.source(instance, input, hint))
            })
            .collect();

        // A source that cannot be typed because of a problem elsewhere must
        // not be blamed on this node as well.
        let blocked = sources
            .iter()
            .any(|(_, source)| matches!(source, Sourced::Unknown | Sourced::Rejected(_)));
        let mut conflicting: BTreeSet<PortId> = BTreeSet::new();
        if definition.is_generic() {
            for (input, source) in &sources {
                if let Sourced::Typed(_, ty) = source {
                    inference.unify(registry, &input.id, &input.ty, ty, true);
                }
            }
            for (input, source) in &sources {
                if let (Type::Var { var }, Sourced::Literal(literal)) = (&input.ty, source) {
                    if !inference.bindings.contains_key(var) {
                        if let Some(ty) = infer::natural_type(literal) {
                            inference.bindings.insert(
                                var.clone(),
                                infer::Bound {
                                    ty,
                                    origin: format!("the constant on input `{}`", input.id),
                                    widenable: false,
                                },
                            );
                        }
                    }
                }
            }
            for (port, code, message) in std::mem::take(&mut inference.conflicts) {
                conflicting.insert(port.clone());
                diags.push(Diagnostic::error(code, message).at_node(id).at_port(&port));
            }
            // A source of the wrong shape says nothing about the parameters:
            // report it on its port and do not also call them uninferable.
            let misshapen = !inference.mismatches.is_empty();
            for (port, message) in std::mem::take(&mut inference.mismatches) {
                conflicting.insert(port.clone());
                diags.push(
                    Diagnostic::error("type-mismatch", message)
                        .at_node(id)
                        .at_port(&port),
                );
            }
            for param in &definition.type_params {
                match inference.bindings.get(&param.id) {
                    None if blocked || misshapen => {}
                    None => diags.push(
                        Diagnostic::error(
                            "unresolved-type-parameter",
                            format!(
                                "cannot infer type parameter `{}` ({}); connect an input that determines it or choose the type explicitly",
                                param.id, param.display_name
                            ),
                        )
                        .at_node(id),
                    ),
                    Some(bound) => {
                        let capabilities = registry.capabilities(&bound.ty);
                        for capability in &param.constraints {
                            if !capabilities.has(*capability) {
                                diags.push(
                                    Diagnostic::error(
                                        "constraint-not-satisfied",
                                        format!(
                                            "type parameter `{}` must be {capability}, but `{}` ({}) is not",
                                            param.id, bound.ty, bound.origin
                                        ),
                                    )
                                    .at_node(id),
                                );
                            }
                        }
                    }
                }
            }
        }
        let substitution = inference.substitution();

        let mut types = NodeTypes {
            type_args: substitution.clone(),
            ..NodeTypes::default()
        };
        for output in &definition.outputs {
            let ty = output.ty.substitute(&substitution);
            if !ty.is_concrete() {
                continue;
            }
            match type_problem(registry, &ty) {
                Some(problem) => diags.push(problem.at_node(id).at_port(&output.id)),
                None => {
                    types.outputs.insert(output.id.clone(), ty);
                }
            }
        }

        let mut inputs = Vec::new();
        for (input, source) in sources {
            let located = |d: Diagnostic| d.at_node(id).at_port(&input.id);
            if let (Some(Binding::Expression(_)), Sourced::Typed(_, ty)) =
                (instance.inputs.get(&input.id), &source)
            {
                types.expressions.insert(input.id.clone(), ty.clone());
            }
            let expected = input.ty.substitute(&substitution);
            if !expected.is_concrete() {
                // The unresolved parameter has been reported at the node.
                match source {
                    Sourced::Invalid(diagnostic) => diags.push(located(diagnostic)),
                    Sourced::Rejected(diagnostics) => {
                        diags.extend(diagnostics.into_iter().map(located));
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(problem) = type_problem(registry, &expected) {
                diags.push(located(problem));
                continue;
            }
            types.inputs.insert(input.id.clone(), expected.clone());
            let outcome = match source {
                Sourced::Literal(literal) => {
                    let what = if instance.inputs.contains_key(&input.id) {
                        "constant"
                    } else {
                        "default value"
                    };
                    registry
                        .value_from_literal(&literal, &expected)
                        .map_err(|e| {
                            vec![Diagnostic::error("type-mismatch", format!("{what}: {e}"))]
                        })
                        .and_then(|value| {
                            // A constant outside the input's declared range.
                            let number = match &value {
                                Value::Int(v) => Some(*v as f64),
                                Value::Float(v) => Some(*v),
                                _ => None,
                            };
                            match (input.range, number) {
                                (Some(range), Some(number)) if !range.contains(number) => {
                                    Err(vec![Diagnostic::error(
                                        "value-out-of-range",
                                        format!(
                                            "{what} {number} of `{}` must be {range}",
                                            input.display_name
                                        ),
                                    )])
                                }
                                _ => Ok((Resolved::Const(value), None)),
                            }
                        })
                }
                Sourced::Missing => match registry.default_value(&expected) {
                    Some(value) => Ok((Resolved::Const(value), None)),
                    None => Err(vec![Diagnostic::error(
                        "missing-input",
                        format!(
                            "input `{}` has no default and must be bound",
                            input.display_name
                        ),
                    )]),
                },
                // The conflict on this port already says what is wrong.
                Sourced::Typed(..) if conflicting.contains(&input.id) => Err(Vec::new()),
                Sourced::Typed(resolved, ty) => convertible(registry, &ty, &expected)
                    .map(|conversion| (resolved, conversion))
                    .map_err(|diagnostic| vec![*diagnostic]),
                Sourced::Invalid(diagnostic) => Err(vec![diagnostic]),
                Sourced::Rejected(diagnostics) => Err(diagnostics),
                Sourced::Unknown => Err(Vec::new()),
            };
            match outcome {
                Ok((source, conversion)) => inputs.push(ResolvedInput {
                    port: input.id.clone(),
                    source,
                    conversion,
                }),
                Err(problems) => diags.extend(problems.into_iter().map(located)),
            }
        }
        (types, inputs)
    }
}

fn topological_order<T: Ord + Copy>(deps: &BTreeMap<T, BTreeSet<T>>) -> Vec<T> {
    let mut remaining: BTreeMap<T, usize> = deps.iter().map(|(id, d)| (*id, d.len())).collect();
    let mut dependents: BTreeMap<T, Vec<T>> = BTreeMap::new();
    for (id, node_deps) in deps {
        for dep in node_deps {
            dependents.entry(*dep).or_default().push(*id);
        }
    }
    let mut ready: BTreeSet<T> = remaining
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::with_capacity(deps.len());
    while let Some(id) = ready.pop_first() {
        order.push(id);
        for dependent in dependents.get(&id).into_iter().flatten() {
            if let Some(count) = remaining.get_mut(dependent) {
                *count -= 1;
                if *count == 0 {
                    ready.insert(*dependent);
                }
            }
        }
    }
    order
}

/// Nodes that lie on a cycle or between two cycles: the unordered nodes minus
/// those that merely sit downstream of a cycle.
fn cycle_members<T: Ord + Copy>(deps: &BTreeMap<T, BTreeSet<T>>, ordered: &[T]) -> Vec<T> {
    let ordered: BTreeSet<T> = ordered.iter().copied().collect();
    let mut left: BTreeSet<T> = deps
        .keys()
        .copied()
        .filter(|id| !ordered.contains(id))
        .collect();
    loop {
        let removable: Vec<T> = left
            .iter()
            .copied()
            .filter(|candidate| {
                !left.iter().any(|other| {
                    deps.get(other)
                        .is_some_and(|other_deps| other_deps.contains(candidate))
                })
            })
            .collect();
        if removable.is_empty() {
            break;
        }
        for id in removable {
            left.remove(&id);
        }
    }
    left.into_iter().collect()
}
