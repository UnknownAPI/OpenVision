//! What the tests of subgraphs and structured operations share: a test
//! extension defined here against `ov-core`, and helpers that go through
//! public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ov_core::{
    Capabilities, Diagnostic, EnumVariant, ExecContext, Extension, ExtensionId, ExtensionManifest,
    InputDefinition, InterfaceId, Literal, Node, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PortId, Registrar, Registry, RegistryError, SDK_VERSION, TypeDefinition,
    TypeId, Value, VariantId, Version, core_types, stateless,
};
use ov_engine::{
    ExecutionReport, Executor, NodeReport, RunOptions, Validity, WORKFLOW_FORMAT_VERSION, Workflow,
    compile,
};
use serde_json::json;

/// What the probe nodes of one registry have seen, in order.
pub type Log = Arc<Mutex<Vec<String>>>;

struct Counter(i64);

impl Node for Counter {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        self.0 += 1;
        ctx.set_output("count", self.0)
    }
    fn reset(&mut self) {
        self.0 = 0;
    }
}

struct TestExtension {
    log: Log,
}

pub fn port(id: &'static str) -> PortId {
    PortId::from_static(id)
}

fn def(id: &'static str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), id)
}

impl Extension for TestExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.structured"),
            name: "Structured test nodes".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        r.register_node(
            def("test.add")
                .with_input(InputDefinition::new(port("a"), "A", core_types::INT))
                .with_input(
                    InputDefinition::new(port("b"), "B", core_types::INT)
                        .with_default(Literal::Int(1)),
                )
                .with_output(OutputDefinition::new(port("sum"), "Sum", core_types::INT)),
            stateless(|ctx| {
                let sum = ctx.input::<i64>("a")? + ctx.input::<i64>("b")?;
                ctx.set_output("sum", sum)
            }),
        );
        r.register_node(
            def("test.half")
                .with_input(InputDefinition::new(port("x"), "X", core_types::FLOAT))
                .with_output(OutputDefinition::new(port("y"), "Y", core_types::FLOAT)),
            stateless(|ctx| {
                let x: f64 = ctx.input("x")?;
                ctx.set_output("y", x / 2.0)
            }),
        );
        // Fails with a recoverable error if `x` is negative.
        r.register_node(
            def("test.positive")
                .with_input(InputDefinition::new(port("x"), "X", core_types::INT))
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT)),
            stateless(|ctx| {
                let x: i64 = ctx.input("x")?;
                if x < 0 {
                    return Err(
                        NodeError::processing(format!("{x} is negative")).with_code("negative")
                    );
                }
                ctx.set_output("x", x)
            }),
        );
        r.register_node(
            def("test.panic").with_output(OutputDefinition::new(
                port("out"),
                "Out",
                core_types::INT,
            )),
            stateless(|_| panic!("boom")),
        );
        r.register_node(
            def("test.counter")
                .with_output(OutputDefinition::new(
                    port("count"),
                    "Count",
                    core_types::INT,
                ))
                .with_capabilities(Capabilities {
                    stateful: true,
                    deterministic: true,
                    side_effects: false,
                    reads_files: false,
                }),
            Arc::new(|| Ok(Box::new(Counter(0)) as Box<dyn Node>)),
        );
        // Fails with an input/output error the first `failures` times it
        // executes, then passes `x` on.
        r.register_node(
            def("test.flaky")
                .with_input(InputDefinition::new(
                    port("failures"),
                    "Failures",
                    core_types::INT,
                ))
                .with_input(
                    InputDefinition::new(port("x"), "X", core_types::INT)
                        .with_default(Literal::Int(0)),
                )
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT))
                .with_capabilities(Capabilities {
                    stateful: true,
                    deterministic: true,
                    side_effects: false,
                    reads_files: false,
                }),
            Arc::new(|| Ok(Box::new(Flaky(0)) as Box<dyn Node>)),
        );
        // Holds a lease on the `Leases` of the run from its first
        // execution until the run ends. `on_end` makes the release fail.
        r.register_node(
            def("test.lease")
                .with_input(InputDefinition::new(port("tag"), "Tag", core_types::STRING))
                .with_input(
                    InputDefinition::new(port("on_end"), "On End", core_types::STRING)
                        .with_default(Literal::String("ok".into())),
                )
                .with_input(
                    InputDefinition::new(port("x"), "X", core_types::INT)
                        .with_default(Literal::Int(0)),
                )
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT))
                .with_capabilities(Capabilities {
                    stateful: false,
                    deterministic: true,
                    side_effects: true,
                    reads_files: false,
                }),
            Arc::new(|| Ok(Box::new(Lease::default()) as Box<dyn Node>)),
        );
        // Asks for the run's `Leases` without declaring side effects: the
        // metadata a careless extension might leave out.
        r.register_node(
            def("test.undeclared_lease").with_output(OutputDefinition::new(
                port("x"),
                "X",
                core_types::INT,
            )),
            stateless(|ctx| {
                let leases = ctx.resource::<Leases>()?;
                leases.0.lock().unwrap().push("open undeclared".into());
                ctx.set_output("x", 0i64)
            }),
        );
        // Requests cancellation of the run it is part of, then succeeds.
        r.register_node(
            def("test.cancel")
                .with_input(
                    InputDefinition::new(port("when"), "When", core_types::BOOL)
                        .with_default(Literal::Bool(true)),
                )
                .with_output(OutputDefinition::new(port("out"), "Out", core_types::INT)),
            stateless(|ctx| {
                if ctx.input::<bool>("when")? {
                    ctx.cancellation().cancel();
                }
                ctx.set_output("out", 0i64)
            }),
        );
        // Records that it ran and passes its input on.
        let log = Arc::clone(&self.log);
        r.register_node(
            def("test.probe")
                .with_input(InputDefinition::new(port("tag"), "Tag", core_types::STRING))
                .with_input(
                    InputDefinition::new(port("x"), "X", core_types::INT)
                        .with_default(Literal::Int(0)),
                )
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT))
                .with_capabilities(Capabilities {
                    stateful: false,
                    deterministic: true,
                    side_effects: true,
                    reads_files: false,
                }),
            stateless(move |ctx| {
                let tag: Arc<str> = ctx.input("tag")?;
                log.lock().unwrap().push(tag.to_string());
                let x: i64 = ctx.input("x")?;
                ctx.set_output("x", x)
            }),
        );
        // Records the integer `n` and passes `x` on.
        let log = Arc::clone(&self.log);
        r.register_node(
            def("test.record")
                .with_input(InputDefinition::new(port("n"), "N", core_types::INT))
                .with_input(
                    InputDefinition::new(port("x"), "X", core_types::INT)
                        .with_default(Literal::Int(0)),
                )
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT))
                .with_capabilities(Capabilities {
                    stateful: false,
                    deterministic: true,
                    side_effects: true,
                    reads_files: false,
                }),
            stateless(move |ctx| {
                let n: i64 = ctx.input("n")?;
                log.lock().unwrap().push(n.to_string());
                let x: i64 = ctx.input("x")?;
                ctx.set_output("x", x)
            }),
        );
        // Works for `us` microseconds, notes that it ran, passes `x` on. It is
        // pure as far as the engine is concerned: the note is for the test.
        let log = Arc::clone(&self.log);
        r.register_node(
            def("test.work")
                .with_input(InputDefinition::new(port("us"), "Time", core_types::INT))
                .with_input(
                    InputDefinition::new(port("x"), "X", core_types::INT)
                        .with_default(Literal::Int(0)),
                )
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT)),
            stateless(move |ctx| {
                let time = std::time::Duration::from_micros(ctx.input::<i64>("us")? as u64);
                let x: i64 = ctx.input("x")?;
                if ctx.base_dir().as_os_str() == "note" {
                    log.lock().unwrap().push(format!("work {x}"));
                }
                let start = std::time::Instant::now();
                while start.elapsed() < time {
                    std::hint::spin_loop();
                }
                ctx.set_output("x", x)
            }),
        );
        // Waits until `parties` of its kind are executing at the same time.
        let inside = Arc::new((Mutex::new(0i64), std::sync::Condvar::new()));
        r.register_node(
            def("test.meet")
                .with_input(InputDefinition::new(
                    port("parties"),
                    "Parties",
                    core_types::INT,
                ))
                .with_input(
                    InputDefinition::new(port("x"), "X", core_types::INT)
                        .with_default(Literal::Int(0)),
                )
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT)),
            stateless(move |ctx| {
                let parties: i64 = ctx.input("parties")?;
                let x: i64 = ctx.input("x")?;
                let (count, arrived) = &*inside;
                let mut count = count.lock().unwrap();
                *count += 1;
                arrived.notify_all();
                let patience = std::time::Duration::from_millis(500);
                let (mut count, waited) = arrived
                    .wait_timeout_while(count, patience, |count| *count < parties)
                    .unwrap();
                if waited.timed_out() {
                    *count -= 1;
                    return Err(NodeError::processing("nobody came"));
                }
                ctx.set_output("x", x)
            }),
        );
        // The length of a file.
        r.register_node(
            def("test.length")
                .with_input(InputDefinition::new(
                    port("path"),
                    "Path",
                    core_types::STRING,
                ))
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT))
                .with_capabilities(Capabilities::READS_FILES),
            stateless(|ctx| {
                let path: Arc<str> = ctx.input("path")?;
                let file = ctx.resolve_path(&path);
                let text = std::fs::read(&file).map_err(|e| NodeError::io(e.to_string()))?;
                std::thread::sleep(std::time::Duration::from_micros(200));
                ctx.set_output("x", text.len() as i64)
            }),
        );
        // The number in a file.
        r.register_node(
            def("test.number")
                .with_input(InputDefinition::new(
                    port("path"),
                    "Path",
                    core_types::STRING,
                ))
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT))
                .with_capabilities(Capabilities::READS_FILES),
            stateless(|ctx| {
                let path: Arc<str> = ctx.input("path")?;
                let file = ctx.resolve_path(&path);
                let text =
                    std::fs::read_to_string(&file).map_err(|e| NodeError::io(e.to_string()))?;
                std::thread::sleep(std::time::Duration::from_micros(200));
                let number: i64 = text.parse().map_err(|_| NodeError::io("no number"))?;
                ctx.set_output("x", number)
            }),
        );
        // A number nobody can foresee.
        let next = std::sync::atomic::AtomicI64::new(0);
        r.register_node(
            def("test.tick")
                .with_output(OutputDefinition::new(port("x"), "X", core_types::INT))
                .with_capabilities(Capabilities {
                    stateful: false,
                    deterministic: false,
                    side_effects: false,
                    reads_files: false,
                }),
            stateless(move |ctx| {
                let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_micros(200));
                ctx.set_output("x", n)
            }),
        );
        r.register_node(
            def("test.at_least")
                .with_input(InputDefinition::new(port("a"), "A", core_types::INT))
                .with_input(InputDefinition::new(port("b"), "B", core_types::INT))
                .with_output(OutputDefinition::new(port("yes"), "Yes", core_types::BOOL)),
            stateless(|ctx| {
                let yes = ctx.input::<i64>("a")? >= ctx.input::<i64>("b")?;
                ctx.set_output("yes", yes)
            }),
        );
        r.register_type(TypeDefinition::enumeration(
            TypeId::from_static("test.size"),
            "Size",
            "How large a part is.",
            vec![
                EnumVariant::new(VariantId::from_static("small"), "Small"),
                EnumVariant::new(VariantId::from_static("medium"), "Medium"),
                EnumVariant::new(VariantId::from_static("large"), "Large"),
            ],
        ));
        Ok(())
    }
}

/// What `test.lease` nodes act on: a record of leases taken and returned.
#[derive(Default)]
pub struct Leases(pub Mutex<Vec<String>>);

impl Leases {
    pub fn events(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    /// Leases taken and not returned.
    pub fn open(&self) -> usize {
        let events = self.events();
        let count = |prefix: &str| events.iter().filter(|e| e.starts_with(prefix)).count();
        count("open ") - count("close ")
    }
}

#[derive(Default)]
struct Lease {
    held: Option<(Arc<Leases>, String, String)>,
}

impl Node for Lease {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let tag: Arc<str> = ctx.input("tag")?;
        if self.held.is_none() {
            let leases = ctx.resource::<Leases>()?;
            leases.0.lock().unwrap().push(format!("open {tag}"));
            let on_end: Arc<str> = ctx.input("on_end")?;
            self.held = Some((leases, tag.to_string(), on_end.to_string()));
        }
        let x: i64 = ctx.input("x")?;
        ctx.set_output("x", x)
    }

    fn end_run(&mut self) -> Result<(), NodeError> {
        let Some((leases, tag, on_end)) = self.held.take() else {
            return Ok(());
        };
        leases.0.lock().unwrap().push(format!("close {tag}"));
        match on_end.as_str() {
            "fail" => Err(NodeError::io(format!("could not return `{tag}`"))),
            "panic" => panic!("lost `{tag}`"),
            _ => Ok(()),
        }
    }
}

struct Flaky(i64);

impl Node for Flaky {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        self.0 += 1;
        if self.0 <= ctx.input::<i64>("failures")? {
            return Err(NodeError::io(format!("not ready (attempt {})", self.0)));
        }
        let x: i64 = ctx.input("x")?;
        ctx.set_output("x", x)
    }

    fn reset(&mut self) {
        self.0 = 0;
    }
}

pub fn registry_with_log() -> (Registry, Log) {
    let log: Log = Arc::default();
    let mut registry = Registry::with_core().unwrap();
    registry
        .load(&TestExtension {
            log: Arc::clone(&log),
        })
        .unwrap();
    (registry, log)
}

pub fn registry() -> Registry {
    registry_with_log().0
}

/// A workflow written as it is in a file, without the header.
pub fn workflow(body: serde_json::Value) -> Workflow {
    let mut document = json!({
        "format": "openvision.workflow",
        "format_version": WORKFLOW_FORMAT_VERSION,
        "name": "test",
    });
    for (key, value) in body.as_object().unwrap() {
        document[key] = value.clone();
    }
    Workflow::from_json(&document.to_string()).unwrap()
}

pub fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
    diagnostics.iter().map(|d| d.code).collect()
}

/// The codes of the diagnostics at one node of the workflow's own graph.
pub fn codes_at(diagnostics: &[Diagnostic], node: &str) -> Vec<&'static str> {
    diagnostics
        .iter()
        .filter(|d| d.location.node.as_ref().is_some_and(|n| n.as_str() == node))
        .map(|d| d.code)
        .collect()
}

pub fn inputs(values: &[(&'static str, Value)]) -> BTreeMap<InterfaceId, Value> {
    values
        .iter()
        .map(|(id, value)| (InterfaceId::from_static(id), value.clone()))
        .collect()
}

pub fn executor(workflow: &Workflow, registry: &Registry) -> Executor {
    let result = compile(workflow, registry);
    let plan = result
        .plan
        .unwrap_or_else(|| panic!("does not compile: {:?}", result.diagnostics));
    Executor::new(plan).unwrap()
}

pub fn run(workflow: &Workflow, values: &[(&'static str, Value)]) -> ExecutionReport {
    executor(workflow, &registry()).run(&inputs(values), &RunOptions::default())
}

pub fn output(report: &ExecutionReport, id: &'static str) -> Value {
    let published = &report.outputs[&InterfaceId::from_static(id)];
    assert_eq!(published.validity, Validity::Valid, "output `{id}`");
    published.value.clone().unwrap()
}

pub fn int(report: &ExecutionReport, id: &'static str) -> i64 {
    match output(report, id) {
        Value::Int(value) => value,
        other => panic!("output `{id}` is {other:?}"),
    }
}

pub fn node_report<'a>(report: &'a ExecutionReport, id: &'static str) -> &'a NodeReport {
    report
        .nodes
        .iter()
        .find(|node| node.node.as_str() == id)
        .unwrap()
}

/// `add_two(x: int, extra: int = 2) -> (total: int)`.
pub fn add_two() -> serde_json::Value {
    json!({
        "name": "Add two",
        "inputs": {
            "x": {"type": "core.int"},
            "extra": {"type": "core.int", "default": 2}
        },
        "outputs": {"total": {"type": "core.int", "source": {"node": "sum", "port": "sum"}}},
        "nodes": {"sum": {"type": "test.add", "type_version": 1,
            "inputs": {"a": {"input": "x"}, "b": {"input": "extra"}}}}
    })
}

pub fn ints(values: &[i64]) -> Value {
    Value::list(
        ov_core::Type::from(core_types::INT),
        values.iter().map(|value| Value::Int(*value)).collect(),
    )
    .unwrap()
}

/// The integers of a published list.
pub fn int_list(report: &ExecutionReport, id: &'static str) -> Vec<i64> {
    match output(report, id) {
        Value::List(list) => list
            .items()
            .iter()
            .map(|item| match item {
                Value::Int(value) => *value,
                other => panic!("an item of `{id}` is {other:?}"),
            })
            .collect(),
        other => panic!("output `{id}` is {other:?}"),
    }
}
