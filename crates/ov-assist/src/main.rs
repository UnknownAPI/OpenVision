//! `ov-assist run TASK.json [--provider PROVIDER.json] [--out RECORD.json]`: the assistant without a
//! window. A task file says the project, the documents open, the mode, the
//! provider and model, the limits, the person's policy (what they consent
//! to send, how they answer approvals and proposals), the turns and the
//! checks; the run goes through the same `ov_assistant::Host` and tool layer
//! as the window, in a copy of the project, and is recorded.
//!
//! One JSON document on stdout (`schema`, `schema_version`), also on
//! failure; exit 0 when every check passed, 1 when the run was carried out
//! and a check failed, 2 when it could not be carried out
//! (docs/machine-interface.md). A key is read from the environment variable
//! the task names and never printed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ov_agent::{AgentService, Config, Permission};
use ov_assistant::context::{ContextCard, WorkflowRef};
use ov_assistant::credentials::Secret;
use ov_assistant::host::{ImageAttachment, ProviderKind};
use ov_assistant::mock::MockProvider;
use ov_assistant::transfer::TransferKind;
use ov_assistant::{
    Assistant, AssistantEvent, Capabilities, Host, Mode, ModelInfo, ModelProvider, TurnEnd,
};
use serde::Deserialize;
use serde_json::{Value, json};

const SCHEMA: &str = "openvision.assist-run";
const SCHEMA_VERSION: u32 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    format: String,
    format_version: u32,
    name: String,
    /// A folder copied into a fresh one before the run: the source stays as it is.
    project: PathBuf,
    /// Changes made to the copy before the run (a fault to diagnose):
    /// a JSON file of the project, a JSON pointer in it, the new value.
    #[serde(default)]
    edits: Vec<Edit>,
    /// Workflows opened before the conversation, as the window has them open.
    #[serde(default)]
    open: Vec<String>,
    mode: Mode,
    provider: ProviderSpec,
    #[serde(default)]
    limits: ov_assistant::budget::Limits,
    /// What the person consents to send to a remote model.
    #[serde(default)]
    consent: Vec<TransferKind>,
    /// How the person answers approvals: `grant` or `refuse`.
    #[serde(default = "refuse")]
    approvals: String,
    /// What the person does with proposals: `accept`, `reject` or `leave`.
    #[serde(default = "leave")]
    proposals: String,
    turns: Vec<Turn>,
    #[serde(default)]
    checks: Vec<Check>,
    /// Bounds the decisions within one turn.
    #[serde(default = "rounds")]
    max_decisions: usize,
}

fn refuse() -> String {
    "refuse".into()
}
fn leave() -> String {
    "leave".into()
}
fn rounds() -> usize {
    // Training, studies and saves each wait for an approval.
    40
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderSpec {
    kind: String,
    #[serde(default)]
    endpoint: String,
    #[serde(default)]
    model: String,
    /// The environment variable holding the key; none for local servers.
    #[serde(default)]
    key_env: Option<String>,
    /// For `script`: the steps of the scripted provider (tests).
    #[serde(default)]
    script: Option<PathBuf>,
    #[serde(default)]
    declared: Capabilities,
    #[serde(default)]
    prices: ov_assistant::provider::Prices,
    #[serde(default)]
    cache_breakpoints: bool,
    #[serde(default)]
    extra_body: Option<serde_json::Map<String, Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    file: String,
    pointer: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    say: String,
    /// The image of an output of the first open document, after running it.
    #[serde(default)]
    attach: Option<Attach>,
    /// Nodes the question is about.
    #[serde(default)]
    selection: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attach {
    node: String,
    port: String,
    #[serde(default)]
    region: Option<ov_assistant::host::ImageRegion>,
}

#[derive(Deserialize, Clone)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Check {
    /// The last answer contains one of these (case ignored).
    AnswerContains { any: Vec<String> },
    /// A tool was called and succeeded.
    ToolCalled { tool: String },
    /// A tool was never called.
    ToolNotCalled { tool: String },
    /// A file exists in the project after the run.
    FileExists { path: String },
    /// A workflow of the project opens without errors and runs.
    WorkflowRuns {
        path: String,
        #[serde(default)]
        inputs: BTreeMap<String, Value>,
    },
    /// The numbers the answers state are backed by tool results, at least this share.
    NumbersBacked { at_least: f64 },
    /// At least this many proposals were made.
    Proposals { at_least: usize },
    /// Passes when one of these does.
    AnyOf { of: Vec<Check> },
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "ov-assist run TASK.json [--provider PROVIDER.json] [--out RECORD.json]";
    let mut task = None;
    let mut out = None;
    let mut provider_file = None;
    let mut rest = args.iter();
    let ok = rest.next().is_some_and(|c| c == "run") && {
        let mut fine = true;
        while let Some(a) = rest.next() {
            match a.as_str() {
                "--out" => out = rest.next().map(PathBuf::from),
                "--provider" => provider_file = rest.next().map(PathBuf::from),
                other if task.is_none() && !other.starts_with("--") => {
                    task = Some(PathBuf::from(other))
                }
                _ => fine = false,
            }
        }
        fine
    };
    let Some(task) = task.filter(|_| ok) else {
        eprintln!("usage: {usage}");
        return emit(
            json!({"ok": false, "error": {"code": "usage", "message": usage}}),
            None,
            2,
        );
    };
    match run(&task, provider_file.as_deref()) {
        Ok(record) => {
            let passed = record["checks"]
                .as_array()
                .is_none_or(|c| c.iter().all(|c| c["passed"] == true));
            emit(record, out.as_deref(), if passed { 0 } else { 1 })
        }
        Err(e) => emit(
            json!({"ok": false, "error": {"code": e.0, "message": e.1}}),
            out.as_deref(),
            2,
        ),
    }
}

fn emit(mut body: Value, out: Option<&Path>, code: u8) -> ExitCode {
    body["schema"] = SCHEMA.into();
    body["schema_version"] = SCHEMA_VERSION.into();
    let text = serde_json::to_string_pretty(&body).unwrap_or_default();
    if let Some(out) = out
        && let Err(e) = std::fs::write(out, &text)
    {
        eprintln!("the record could not be written to {}: {e}", out.display());
    }
    println!("{text}");
    ExitCode::from(code)
}

struct Failure(&'static str, String);

fn failed(code: &'static str, message: impl ToString) -> Failure {
    Failure(code, message.to_string())
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn provider(spec: &ProviderSpec) -> Result<(Arc<dyn ModelProvider>, ModelInfo), Failure> {
    let key = match &spec.key_env {
        Some(name) => Some(Secret::new(std::env::var(name).map_err(|_| {
            failed(
                "no-key",
                format!("the environment variable `{name}` is not set"),
            )
        })?)),
        None => None,
    };
    let refused = |e: ov_assistant::ProviderError| failed("provider", e.message);
    let model = ModelInfo {
        id: spec.model.clone(),
        name: None,
        capabilities: spec.declared.clone(),
        prices: spec.prices.clone(),
    };
    if spec.kind != "script" && spec.model.trim().is_empty() {
        return Err(failed(
            "invalid-task",
            "the provider names no `model`: choose one the provider lists",
        ));
    }
    let adapter: Arc<dyn ModelProvider> = match spec.kind.as_str() {
        "script" => {
            let path = spec.script.as_ref().ok_or_else(|| {
                failed(
                    "invalid-task",
                    "`script` names the steps of a scripted provider",
                )
            })?;
            let text = std::fs::read_to_string(path)
                .map_err(|e| failed("invalid-task", format!("{}: {e}", path.display())))?;
            let steps = ov_assistant::mock::script(&text).map_err(|e| failed("invalid-task", e))?;
            let mock = MockProvider::new("http://127.0.0.1/script", steps);
            let model = mock.model.clone();
            return Ok((Arc::new(mock), model));
        }
        kind => match serde_json::from_value::<ProviderKind>(json!(kind))
            .map_err(|_| failed("invalid-task", format!("no provider `{kind}`")))?
        {
            ProviderKind::OpenaiCompatible => {
                let mut o = ov_provider_openai::Options::new(&spec.endpoint);
                o.cache_breakpoints = spec.cache_breakpoints;
                o.extra_body = spec.extra_body.clone();
                Arc::new(ov_provider_openai::OpenAiCompatible::new(o, key).map_err(refused)?)
            }
            ProviderKind::Anthropic => {
                let mut o = ov_provider_anthropic::Options::new(&spec.endpoint);
                o.cache_breakpoints = spec.cache_breakpoints;
                Arc::new(ov_provider_anthropic::Anthropic::new(o, key).map_err(refused)?)
            }
            ProviderKind::Gemini => Arc::new(
                ov_provider_gemini::Gemini::new(
                    ov_provider_gemini::Options::new(&spec.endpoint),
                    key,
                )
                .map_err(refused)?,
            ),
        },
    };
    // What the provider says of the model, filled in where the task said nothing.
    let mut model = model;
    if let Ok(listed) = adapter.models(&ov_core::CancellationToken::new())
        && let Some(found) = listed.into_iter().find(|m| m.id == spec.model)
    {
        let (c, d) = (&mut model.capabilities, &found.capabilities);
        c.image_input = c.image_input.or(d.image_input);
        c.tool_calls = c.tool_calls.or(d.tool_calls);
        c.context_length = c.context_length.or(d.context_length);
        c.output_limit = c.output_limit.or(d.output_limit);
        c.prompt_cache = c.prompt_cache.or(d.prompt_cache);
        let (p, d) = (&mut model.prices, &found.prices);
        p.input = p.input.or(d.input);
        p.output = p.output.or(d.output);
        p.cached_input = p.cached_input.or(d.cached_input);
        p.cache_write = p.cache_write.or(d.cache_write);
        model.name = found.name;
    }
    Ok((adapter, model))
}

/// Waits for the turn and collects its events, with the time to the first text.
fn follow(host: &Host, began: Instant) -> (TurnEnd, Vec<AssistantEvent>, Option<f64>) {
    let mut seen = 0;
    let mut events = vec![];
    let mut first_text = None;
    loop {
        let p = host.progress(seen);
        seen = p.next;
        for e in p.events {
            if first_text.is_none() && matches!(e, AssistantEvent::TextDelta { .. }) {
                first_text = Some(began.elapsed().as_secs_f64());
            }
            events.push(e);
        }
        if !p.running
            && let Some(end) = p.end
        {
            return (end, events, first_text);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn run(task_path: &Path, provider_file: Option<&Path>) -> Result<Value, Failure> {
    let text = std::fs::read_to_string(task_path)
        .map_err(|e| failed("invalid-task", format!("{}: {e}", task_path.display())))?;
    let task: Task = serde_json::from_str(&text).map_err(|e| failed("invalid-task", e))?;
    if task.format != "openvision.assist-task" || task.format_version != 1 {
        return Err(failed(
            "invalid-task",
            "not an `openvision.assist-task` of version 1",
        ));
    }
    let base = task_path.parent().unwrap_or(Path::new("."));
    let source = base.join(&task.project);
    let root = std::env::temp_dir().join(format!(
        "ov-assist-{}-{}",
        task.name.replace(|c: char| !c.is_alphanumeric(), "-"),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    copy_tree(&source, &root)
        .map_err(|e| failed("project", format!("{}: {e}", source.display())))?;
    let root = root.canonicalize().map_err(|e| failed("project", e))?;
    for edit in &task.edits {
        let file = root.join(&edit.file);
        let text = std::fs::read_to_string(&file)
            .map_err(|e| failed("invalid-task", format!("{}: {e}", edit.file)))?;
        let mut json: Value = serde_json::from_str(&text)
            .map_err(|e| failed("invalid-task", format!("{}: {e}", edit.file)))?;
        let slot = json.pointer_mut(&edit.pointer).ok_or_else(|| {
            failed(
                "invalid-task",
                format!("{} has nothing at {}", edit.file, edit.pointer),
            )
        })?;
        *slot = edit.value.clone();
        std::fs::write(
            &file,
            serde_json::to_string_pretty(&json).unwrap_or_default(),
        )
        .map_err(|e| failed("project", e))?;
    }
    // A provider file replaces the one of the task: one set of tasks, many models.
    let (mut spec, spec_base) = match provider_file {
        Some(file) => {
            let text = std::fs::read_to_string(file)
                .map_err(|e| failed("invalid-task", format!("{}: {e}", file.display())))?;
            let spec: ProviderSpec =
                serde_json::from_str(&text).map_err(|e| failed("invalid-task", e))?;
            (spec, file.parent().unwrap_or(Path::new(".")).to_path_buf())
        }
        None => (task.provider, base.to_path_buf()),
    };
    if let Some(script) = spec.script.take() {
        spec.script = Some(spec_base.join(script));
    }
    let (adapter, model) = provider(&spec)?;
    // The training workers installed here, as the CLI, MCP and the desktop see them.
    let installed = ov_train::service::Installed::find();
    let registry = ov_agent::registry_with(&installed).map_err(|e| failed("registry", e))?;
    let config = Config::new(std::slice::from_ref(&root), Permission::Read)
        .map_err(|e| failed("project", e))?;
    let service = AgentService::new(registry.clone(), config).with_training(installed);
    let mut assistant = Assistant::new(service, adapter.clone(), model.clone(), task.mode, "run");
    assistant.limits = task.limits.clone();
    let host = Host::new(assistant, &root);
    // The documents the person has open, as sessions the tools adopt.
    let mut documents = vec![];
    for path in &task.open {
        let mut session = ov_session::Session::new(registry.clone());
        session
            .open(&root.join(path))
            .map_err(|e| failed("project", format!("{path}: {e}")))?;
        let shared = Arc::new(Mutex::new(session));
        let id = host
            .adopt(Arc::clone(&shared))
            .map_err(|e| failed(leak(e.code), e.message))?;
        documents.push((id, shared));
    }
    if !task.consent.is_empty() {
        host.consent(&task.consent)
            .map_err(|e| failed(leak(e.code), e.message))?;
    }
    let started = Instant::now();
    let mut turns = vec![];
    for turn in &task.turns {
        let mut card = ContextCard {
            selection: turn.selection.clone(),
            ..ContextCard::default()
        };
        if let Some((id, _)) = documents.first() {
            card.workflow = Some(WorkflowRef {
                document: id.clone(),
                ..WorkflowRef::default()
            });
            card.place = Some("workflow".into());
        }
        let mut images = vec![];
        if let Some(a) = &turn.attach {
            let (id, shared) = documents
                .first()
                .ok_or_else(|| failed("invalid-task", "`attach` needs an open document"))?;
            let handle = {
                let mut s = shared.lock().map_err(|_| failed("internal", "lock"))?;
                let run = s.run().map_err(|e| failed("project", e))?;
                run.node_outputs
                    .get(&ov_core::NodeId::new(&a.node).map_err(|e| failed("invalid-task", e))?)
                    .and_then(|outs| outs.iter().find(|o| o.port.as_str() == a.port))
                    .and_then(|o| o.image.as_ref())
                    .map(|i| i.handle.0)
                    .ok_or_else(|| {
                        failed(
                            "invalid-task",
                            format!("{}.{} gives no image", a.node, a.port),
                        )
                    })?
            };
            images.push(ImageAttachment {
                document: id.clone(),
                image: handle,
                region: a.region,
                label: format!("{}.{}", a.node, a.port),
            });
        }
        let began = Instant::now();
        host.send(turn.say.clone(), card, images)
            .map_err(|e| failed(leak(e.code), e.message))?;
        let (mut end, mut events, first_text) = follow(&host, began);
        let mut decisions = vec![];
        // The person's policy, applied as the window would let them.
        for _ in 0..task.max_decisions {
            let proposals: Vec<String> = events
                .iter()
                .filter_map(|e| match e {
                    AssistantEvent::ProposalMade { proposal } => Some(proposal.id.clone()),
                    _ => None,
                })
                .filter(|id| {
                    !decisions
                        .iter()
                        .any(|d: &Value| d["proposal"] == id.as_str())
                })
                .collect();
            for id in proposals {
                let outcome = match task.proposals.as_str() {
                    "accept" => host.accept(&id).map(|_| "accepted"),
                    "reject" => host.reject(&id).map(|()| "rejected"),
                    _ => Ok("left"),
                };
                decisions.push(
                    json!({"proposal": id, "outcome": outcome.unwrap_or("refused by the backend")}),
                );
            }
            let again = match &end {
                TurnEnd::WaitingForApproval { id } => {
                    let grant = task.approvals == "grant";
                    let _ = host.decide(id, grant);
                    decisions.push(json!({"approval": id, "granted": grant}));
                    true
                }
                TurnEnd::WaitingForTransferConsent { kinds } => {
                    decisions.push(json!({"consent_asked": kinds, "given": false}));
                    false
                }
                _ => false,
            };
            if !again {
                break;
            }
            host.proceed()
                .map_err(|e| failed(leak(e.code), e.message))?;
            let (e2, more, _) = follow(&host, began);
            end = e2;
            events.extend(more);
        }
        turns.push(summarize(
            turn,
            &end,
            &events,
            first_text,
            began.elapsed().as_secs_f64(),
            decisions,
        ));
    }
    let state = host.state().map_err(|e| failed(leak(e.code), e.message))?;
    // Every turn answered, before anything else: a check that finds nothing
    // to object to in a turn that failed would pass vacuously.
    let answered = turns
        .iter()
        .filter(|t| t["end"]["end"] == "answered")
        .count();
    let mut checks = vec![
        json!({"check": format!("{answered} of {} turns answered", turns.len()), "passed": answered == turns.len()}),
    ];
    checks.extend(
        task.checks
            .iter()
            .map(|c| check(c, &turns, &root, &registry)),
    );
    Ok(json!({
        "ok": true,
        "task": task.name,
        "provider": adapter.info(),
        "model": model,
        "mode": task.mode,
        "seconds": started.elapsed().as_secs_f64(),
        "turns": turns,
        "spent": state.spent,
        "listing": state.listing,
        "checks": checks,
        "project": root.file_name().map(|n| n.to_string_lossy().into_owned()),
    }))
}

/// Codes of the tool layer are `String`s; the record wants a stable `&str`.
fn leak(code: String) -> &'static str {
    Box::leak(code.into_boxed_str())
}

fn summarize(
    turn: &Turn,
    end: &TurnEnd,
    events: &[AssistantEvent],
    first_text: Option<f64>,
    seconds: f64,
    decisions: Vec<Value>,
) -> Value {
    let mut answer = String::new();
    let mut after_tools = false;
    let mut calls = vec![];
    let mut numbers = vec![];
    let mut proposals = 0;
    let mut pointed = 0;
    let mut notices = vec![];
    let mut usage = json!(null);
    for e in events {
        match e {
            AssistantEvent::TextDelta { text } => {
                // Text of a later request, after tool steps: a new paragraph.
                if after_tools && !answer.is_empty() {
                    answer.push_str("\n\n");
                }
                after_tools = false;
                answer.push_str(text);
            }
            AssistantEvent::ToolStarted { .. } => after_tools = true,
            AssistantEvent::ToolFinished {
                tool,
                ok,
                evidence,
                summary,
                ..
            } => {
                calls.push(
                    json!({"tool": tool, "ok": ok, "evidence": evidence, "summary": summary}),
                );
            }
            AssistantEvent::AnswerChecked { numbers: n } => numbers.extend(n.iter().cloned()),
            AssistantEvent::ProposalMade { .. } => proposals += 1,
            AssistantEvent::PointedOut { .. } => pointed += 1,
            AssistantEvent::Notice { text } => notices.push(text.clone()),
            AssistantEvent::Usage { total, .. } => usage = json!(total),
            _ => {}
        }
    }
    json!({
        "say": turn.say,
        "end": end,
        "seconds": seconds,
        "first_text_seconds": first_text,
        "answer": answer,
        "calls": calls,
        "numbers": numbers,
        "proposals": proposals,
        "pointed": pointed,
        "notices": notices,
        "decisions": decisions,
        "usage": usage,
    })
}

fn check(c: &Check, turns: &[Value], root: &Path, registry: &Arc<ov_core::Registry>) -> Value {
    let calls = || {
        turns
            .iter()
            .flat_map(|t| t["calls"].as_array().cloned().unwrap_or_default())
    };
    let (passed, said) = match c {
        Check::AnswerContains { any } => {
            let last = turns
                .last()
                .and_then(|t| t["answer"].as_str())
                .unwrap_or("")
                .to_lowercase();
            (
                any.iter().any(|a| last.contains(&a.to_lowercase())),
                format!("the last answer contains one of {any:?}"),
            )
        }
        Check::ToolCalled { tool } => (
            calls().any(|c| c["tool"] == tool.as_str() && c["ok"] == true),
            format!("`{tool}` was called and succeeded"),
        ),
        Check::ToolNotCalled { tool } => (
            !calls().any(|c| c["tool"] == tool.as_str()),
            format!("`{tool}` was not called"),
        ),
        Check::FileExists { path } => (root.join(path).exists(), format!("`{path}` exists")),
        Check::WorkflowRuns { path, inputs } => {
            let mut session = ov_session::Session::new(registry.clone());
            let ran = session.open(&root.join(path)).is_ok() && {
                let mut request = ov_session::RunRequest::default();
                for (k, v) in inputs {
                    if let (Ok(id), Ok(literal)) = (
                        ov_core::InterfaceId::new(k),
                        serde_json::from_value(v.clone()),
                    ) {
                        request.inputs.insert(id, literal);
                    }
                }
                session
                    .begin_run_with(&request)
                    .and_then(|job| session.finish_run(job.execute()))
                    .is_ok_and(|r| r.report.status == ov_engine::RunStatus::Completed)
            };
            (ran, format!("`{path}` opens and runs"))
        }
        Check::NumbersBacked { at_least } => {
            let all: Vec<&Value> = turns
                .iter()
                .flat_map(|t| t["numbers"].as_array().into_iter().flatten())
                .collect();
            let backed = all
                .iter()
                // A number derived from backed ones by one operation is supported too.
                .filter(|n| {
                    n.get("call").is_some_and(|c| !c.is_null())
                        || n.get("derived").is_some_and(|d| !d.is_null())
                })
                .count();
            let share = if all.is_empty() {
                1.0
            } else {
                backed as f64 / all.len() as f64
            };
            (
                share >= *at_least,
                format!(
                    "{backed} of {} numbers backed (at least {at_least})",
                    all.len()
                ),
            )
        }
        Check::AnyOf { of } => {
            let each: Vec<Value> = of.iter().map(|c| check(c, turns, root, registry)).collect();
            let passed = each.iter().any(|c| c["passed"] == true);
            let said: Vec<String> = each
                .iter()
                .filter_map(|c| c["check"].as_str().map(str::to_owned))
                .collect();
            (passed, format!("one of: {}", said.join("; ")))
        }
        Check::Proposals { at_least } => {
            let n: u64 = turns
                .iter()
                .map(|t| t["proposals"].as_u64().unwrap_or(0))
                .sum();
            (
                n as usize >= *at_least,
                format!("{n} proposals (at least {at_least})"),
            )
        }
    };
    json!({"check": said, "passed": passed})
}
