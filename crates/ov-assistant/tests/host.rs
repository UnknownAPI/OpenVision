//! The assistant as an application holds it: a turn on its own thread,
//! read by number; decisions refused while it answers; the person's live
//! document; conversations saved as they go.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ov_agent::{AgentService, Config, Permission};
use ov_assistant::context::ContextCard;
use ov_assistant::conversation::ConversationStore;
use ov_assistant::mock::{MockProvider, script};
use ov_assistant::{Assistant, AssistantEvent, Host, Mode, TurnEnd};
use serde_json::json;

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ov-assistant-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/guarded-log/guarded_log.ovflow.json");
    std::fs::copy(source, dir.join("log.ovflow.json")).unwrap();
    dir
}

fn host(root: &Path, steps: &str, mode: Mode) -> Host {
    let provider = Arc::new(MockProvider::new(
        "http://127.0.0.1:9/v1",
        script(steps).unwrap(),
    ));
    let config = Config::new(&[root.to_path_buf()], Permission::Read).unwrap();
    let service = AgentService::new(ov_agent::registry().unwrap(), config);
    let model = provider.model.clone();
    Host::new(Assistant::new(service, provider, model, mode, "h1"), root)
}

fn wait(host: &Host) -> (TurnEnd, Vec<AssistantEvent>) {
    let started = Instant::now();
    let mut seen = 0;
    let mut events = vec![];
    loop {
        let p = host.progress(seen);
        assert!(p.next >= seen);
        seen = p.next;
        events.extend(p.events);
        if !p.running
            && let Some(end) = p.end
        {
            return (end, events);
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the turn did not end"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn live(root: &Path) -> ov_agent::SharedSession {
    let mut s = ov_session::Session::new(ov_agent::registry().unwrap());
    s.open(&root.join("log.ovflow.json")).unwrap();
    Arc::new(Mutex::new(s))
}

#[test]
fn a_turn_runs_beside_the_window_and_its_conversation_is_kept() {
    let root = project("turn");
    let h = host(
        &root,
        r#"[{"call": {"id": "c1", "name": "list_files", "arguments": {}}}, {"text": "There is one workflow."}]"#,
        Mode::ReadAndExplain,
    );
    h.send("What is here?".into(), ContextCard::default(), vec![])
        .unwrap();
    let (end, events) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            AssistantEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, "There is one workflow.");
    assert!(events.iter().any(
        |e| matches!(e, AssistantEvent::ToolFinished { tool, ok: true, .. } if tool == "list_files")
    ));
    // Reading from the end gives nothing new.
    let p = h.progress(events.len() as u32);
    assert!(p.events.is_empty());
    // Saved without being asked.
    let listed = ConversationStore::of_project(&root).list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(h.state().unwrap().conversation.entries.len(), 4);
}

#[test]
fn decisions_wait_for_the_answer_and_stopping_ends_it_promptly() {
    let root = project("busy");
    let h = host(&root, r#"[{"hang": true}]"#, Mode::Suggest);
    h.send("Think.".into(), ContextCard::default(), vec![])
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        h.set_mode(Mode::Experiment).unwrap_err().code,
        "assistant-busy"
    );
    assert_eq!(h.accept("p1").unwrap_err().code, "assistant-busy");
    assert_eq!(
        h.send("Again.".into(), ContextCard::default(), vec![])
            .unwrap_err()
            .code,
        "assistant-busy"
    );
    let stopped = Instant::now();
    h.cancel();
    let (end, _) = wait(&h);
    assert_eq!(end, TurnEnd::Cancelled);
    assert!(stopped.elapsed() < Duration::from_millis(500));
    // The mode is still the person's choice and nothing was raised.
    assert_eq!(h.state().unwrap().mode, Mode::Suggest);
}

#[test]
fn an_accepted_proposal_changes_the_document_the_person_has_open() {
    let root = project("accept");
    let session = live(&root);
    let base = session.lock().unwrap().revision();
    let steps = json!([
        {"call": {"id": "p1", "name": "propose_change", "arguments": {
            "document": "d1", "expected_revision": base, "summary": "an input",
            "operations": [{"op": "set_workflow_input", "id": "gain",
                "input": {"type": "core.int", "description": "added"}}]}}},
        {"text": "Proposed an input."}
    ]);
    let h = host(&root, &steps.to_string(), Mode::Suggest);
    assert_eq!(h.adopt(Arc::clone(&session)).unwrap(), "d1");
    h.send("Add a gain input.".into(), ContextCard::default(), vec![])
        .unwrap();
    let (end, events) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    let proposal = events
        .iter()
        .find_map(|e| match e {
            AssistantEvent::ProposalMade { proposal } => Some(proposal.id.clone()),
            _ => None,
        })
        .unwrap();
    assert!(
        !session
            .lock()
            .unwrap()
            .workflow()
            .inputs
            .contains_key("gain")
    );
    h.accept(&proposal).unwrap();
    assert!(
        session
            .lock()
            .unwrap()
            .workflow()
            .inputs
            .contains_key("gain")
    );
    assert_eq!(session.lock().unwrap().revision(), base + 1);
    let stored = ConversationStore::of_project(&root).load("h1").unwrap();
    assert!(stored.entries.iter().any(|e| matches!(e, ov_assistant::conversation::Entry::Proposal { status, .. } if status == "accepted")), "{:?}", stored.entries);
}

/// What a Task Center would be told.
#[derive(Default)]
struct Seen {
    said: Mutex<Vec<String>>,
    tokens: Mutex<Vec<ov_core::CancellationToken>>,
}

impl ov_assistant::Activity for Seen {
    fn working(&self, title: Option<&str>, cancel: &ov_core::CancellationToken) {
        self.said
            .lock()
            .unwrap()
            .push(format!("working {}", title.unwrap_or("(again)")));
        self.tokens.lock().unwrap().push(cancel.clone());
    }
    fn event(&self, event: &AssistantEvent) {
        if let AssistantEvent::ToolStarted { tool, .. } = event {
            self.said.lock().unwrap().push(format!("step {tool}"));
        }
    }
    fn ended(&self, end: &TurnEnd) {
        let waits = ov_assistant::host::waits_for_person(end);
        self.said.lock().unwrap().push(if waits {
            "waiting".into()
        } else {
            format!("ended {end:?}")
        });
    }
}

fn remote_host(root: &Path, seen: &Arc<Seen>) -> Host {
    let provider = Arc::new(MockProvider::new(
        "https://models.example.test/v1",
        script(r#"[{"call": {"id": "c1", "name": "list_files", "arguments": {}}}, {"text": "One workflow."}]"#)
            .unwrap(),
    ));
    let config = Config::new(&[root.to_path_buf()], Permission::Read).unwrap();
    let service = AgentService::new(ov_agent::registry().unwrap(), config);
    let model = provider.model.clone();
    Host::new(
        Assistant::new(service, provider, model, Mode::ReadAndExplain, "t1"),
        root,
    )
    .with_activity(Arc::clone(seen) as Arc<dyn ov_assistant::Activity>)
}

#[test]
fn work_that_waits_for_the_person_is_one_piece_of_work_until_it_is_answered() {
    let root = project("activity");
    let seen = Arc::new(Seen::default());
    let h = remote_host(&root, &seen);
    h.send(
        "What is in this project?\nSecond line.".into(),
        ContextCard::default(),
        vec![],
    )
    .unwrap();
    let (end, _) = wait(&h);
    assert!(matches!(end, TurnEnd::WaitingForTransferConsent { .. }));
    let TurnEnd::WaitingForTransferConsent { kinds } = end else {
        unreachable!()
    };
    h.consent(&kinds).unwrap();
    h.proceed().unwrap();
    let (end, _) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    assert_eq!(
        *seen.said.lock().unwrap(),
        [
            "working What is in this project?",
            "waiting",
            "working (again)",
            "step list_files",
            "ended Answered"
        ]
    );
    // Continued under the token it began with: stopped as one.
    let tokens = seen.tokens.lock().unwrap();
    tokens[0].cancel();
    assert!(tokens[1].is_cancelled());
}

#[test]
fn stopping_work_that_waits_for_the_person_ends_it() {
    let root = project("activity-stop");
    let seen = Arc::new(Seen::default());
    let h = remote_host(&root, &seen);
    h.send("Hello".into(), ContextCard::default(), vec![])
        .unwrap();
    let (end, _) = wait(&h);
    assert!(matches!(end, TurnEnd::WaitingForTransferConsent { .. }));
    h.cancel();
    assert_eq!(
        *seen.said.lock().unwrap(),
        ["working Hello", "waiting", "ended Cancelled"]
    );
    assert_eq!(h.progress(0).end, Some(TurnEnd::Cancelled));
    // A new message is new work.
    h.send("Again".into(), ContextCard::default(), vec![])
        .unwrap();
    wait(&h);
    let tokens = seen.tokens.lock().unwrap();
    assert!(!tokens[1].is_cancelled());
}

#[test]
fn an_attached_image_is_read_from_the_document_and_reaches_the_model_with_its_mapping() {
    let root = project("image");
    for f in [
        "foreground_ratio.ovflow.json",
        "foreground_ratio.ovflow.layout.json",
        "sample.ppm",
    ] {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/foreground-ratio")
            .join(f);
        std::fs::copy(from, root.join(f)).unwrap();
    }
    let mut s = ov_session::Session::new(ov_agent::registry().unwrap());
    s.open(&root.join("foreground_ratio.ovflow.json")).unwrap();
    let run = s.run().unwrap();
    let image = run
        .node_outputs
        .values()
        .flatten()
        .find_map(|o| o.image.clone())
        .expect("an image of the run");
    let session = Arc::new(Mutex::new(s));
    let provider = Arc::new(MockProvider::new(
        "http://127.0.0.1:9/v1",
        script(r#"[{"text": "Seen."}]"#).unwrap(),
    ));
    let mut model = provider.model.clone();
    model.capabilities.image_input = Some(true);
    let config = Config::new(std::slice::from_ref(&root), Permission::Read).unwrap();
    let service = AgentService::new(ov_agent::registry().unwrap(), config);
    let h = Host::new(
        Assistant::new(service, provider.clone(), model, Mode::ReadAndExplain, "i1"),
        &root,
    );
    let document = h.adopt(session).unwrap();
    let attached = ov_assistant::ImageAttachment {
        document: document.clone(),
        image: image.handle.0,
        region: Some(ov_assistant::ImageRegion {
            x: 2,
            y: 1,
            width: 2,
            height: 3,
        }),
        label: "gray.image".into(),
    };
    h.send(
        "What is in this part?".into(),
        ContextCard::default(),
        vec![attached.clone()],
    )
    .unwrap();
    let (end, _) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    let requests = provider.requests.lock().unwrap();
    let parts = &requests[0].messages.last().unwrap().parts;
    let said: String = parts
        .iter()
        .filter_map(|p| match p {
            ov_assistant::provider::Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        said.contains("gray.image (image") && said.contains("the part at (2, 1) of 2×3"),
        "{said}"
    );
    assert!(said.contains("kept as `i1`"), "{said}");
    assert!(
        said.contains("\"origin_x\":2.0") || said.contains("\"origin_x\":2"),
        "{said}"
    );
    let png = parts
        .iter()
        .find_map(|p| match p {
            ov_assistant::provider::Part::Image { data_base64, .. } => Some(data_base64.clone()),
            _ => None,
        })
        .expect("the pixels were sent");
    assert!(png.starts_with("iVBORw0KGgo"), "a PNG");
    // An image the document does not hold is refused before anything is sent.
    drop(requests);
    let wrong = ov_assistant::ImageAttachment {
        image: 999_999,
        ..attached
    };
    assert!(
        h.send("And this?".into(), ContextCard::default(), vec![wrong])
            .is_err()
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
}

#[test]
fn a_proposal_is_tried_on_a_copy_before_the_person_decides() {
    let root = project("try");
    for f in [
        "foreground_ratio.ovflow.json",
        "foreground_ratio.ovflow.layout.json",
        "sample.ppm",
    ] {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/foreground-ratio")
            .join(f);
        std::fs::copy(from, root.join(f)).unwrap();
    }
    let mut s = ov_session::Session::new(ov_agent::registry().unwrap());
    s.open(&root.join("foreground_ratio.ovflow.json")).unwrap();
    s.run().unwrap();
    let base = s.revision();
    let before = s.workflow().clone();
    let session = Arc::new(Mutex::new(s));
    let steps = json!([
        {"call": {"id": "p1", "name": "propose_change", "arguments": {
            "document": "d1", "expected_revision": base, "summary": "a stricter threshold",
            "operations": [{"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 250}}]}}},
        {"text": "Proposed."}
    ]);
    let h = host(&root, &steps.to_string(), Mode::Suggest);
    assert_eq!(h.adopt(Arc::clone(&session)).unwrap(), "d1");
    h.send("Be stricter.".into(), ContextCard::default(), vec![])
        .unwrap();
    let (end, _) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    let tried = h.try_proposal("p1").unwrap();
    let trial = tried.trial.expect("a trial");
    assert_eq!(trial["status"], "completed", "{trial}");
    assert!(trial["outputs"]["foreground_pixels"].is_object(), "{trial}");
    assert!(trial["before"]["foreground_pixels"].is_object(), "{trial}");
    assert_ne!(
        trial["outputs"]["foreground_pixels"], trial["before"]["foreground_pixels"],
        "{trial}"
    );
    // The document is as it was; the proposal still waits for the person.
    assert_eq!(session.lock().unwrap().workflow(), &before);
    assert_eq!(session.lock().unwrap().revision(), base);
    assert!(
        h.state()
            .unwrap()
            .proposals
            .iter()
            .any(|p| p.id == "p1" && p.trial.is_some())
    );
    h.accept("p1").unwrap();
    assert_eq!(session.lock().unwrap().revision(), base + 1);
}

#[test]
fn tools_are_listed_all_at_once_unless_they_would_crowd_the_models_context() {
    let root = project("listing");
    let make = |context: Option<u64>, steps: &str| {
        let provider = Arc::new(MockProvider::new(
            "http://127.0.0.1:9/v1",
            script(steps).unwrap(),
        ));
        let mut model = provider.model.clone();
        model.capabilities.context_length = context;
        let config = Config::new(std::slice::from_ref(&root), Permission::Read).unwrap();
        let service = AgentService::new(ov_agent::registry().unwrap(), config);
        Assistant::new(service, provider, model, Mode::ReadAndExplain, "l1")
    };
    let roomy = make(Some(10_000_000), "[]");
    let listing = roomy.listing();
    assert!(listing.all && listing.groups.is_empty());
    let all = roomy.tool_definitions().len();
    // Small: by group, beginning with the core; the same when a local model says nothing.
    let small = make(Some(listing.full_chars), "[]");
    assert!(!small.listing().all);
    assert_eq!(small.listing().groups, ["core"]);
    assert!(small.tool_definitions().len() < all);
    assert!(!make(None, "[]").listing().all);
    // A group grows only when the model asks, and the person is told.
    let h = Host::new(
        make(
            Some(listing.full_chars),
            r#"[{"call": {"id": "c1", "name": "use_tools", "arguments": {"groups": ["images"]}}}, {"text": "Ready."}]"#,
        ),
        &root,
    );
    h.send(
        "Look at the picture.".into(),
        ContextCard::default(),
        vec![],
    )
    .unwrap();
    let (end, events) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AssistantEvent::Notice { text } if text.contains("core, images"))),
        "{events:?}"
    );
    assert_eq!(h.state().unwrap().listing.groups, ["core", "images"]);
}

#[test]
fn what_the_person_declares_fills_only_what_the_address_did_not_say() {
    use ov_assistant::host::{ProviderKind, ProviderSettings};
    let mut model = MockProvider::new("http://127.0.0.1:9/v1", vec![]).model;
    model.capabilities.image_input = Some(false);
    model.capabilities.tool_calls = None;
    model.prices = Default::default();
    let settings: ProviderSettings = serde_json::from_value(json!({
        "endpoint": "https://models.example.test/v1",
        "model": model,
        "declared": {"image_input": true, "tool_calls": true, "parallel_tool_calls": null, "streaming": null, "prompt_cache": null, "context_length": 200000, "output_limit": null},
        "declared_prices": {"input": 0.000003, "output": 0.000015, "cached_input": null, "cache_write": null}
    }))
    .unwrap();
    // Older settings have no kind: they are OpenAI-compatible.
    assert_eq!(settings.kind, ProviderKind::OpenaiCompatible);
    let effective = settings.effective_model().unwrap();
    // The address said no images: the declaration does not overrule it.
    assert_eq!(effective.capabilities.image_input, Some(false));
    assert_eq!(effective.capabilities.tool_calls, Some(true));
    assert_eq!(
        effective.capabilities.context_length,
        Some(100_000),
        "the mock's own"
    );
    assert_eq!(effective.prices.input, Some(0.000003));
    // What was discovered stays as discovered.
    assert_eq!(
        settings.model.as_ref().unwrap().capabilities.tool_calls,
        None
    );
}

#[test]
fn a_resumed_conversation_says_which_workflows_changed_since_it_read_them() {
    use ov_assistant::context::WorkflowRef;
    let root = project("changed");
    let session = live(&root);
    let h = host(&root, r#"[{"text": "It logs."}]"#, Mode::ReadAndExplain);
    let document = h.adopt(Arc::clone(&session)).unwrap();
    let card = ContextCard {
        workflow: Some(WorkflowRef {
            document,
            ..WorkflowRef::default()
        }),
        ..ContextCard::default()
    };
    h.send("What does it do?".into(), card, vec![]).unwrap();
    wait(&h);
    assert!(h.state().unwrap().changed.is_empty());
    // Changed on disk by someone else, then the conversation is resumed.
    let other = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/foreground-ratio/foreground_ratio.ovflow.json");
    std::fs::copy(other, root.join("log.ovflow.json")).unwrap();
    let stored = ConversationStore::of_project(&root).load("h1").unwrap();
    let provider = Arc::new(MockProvider::new("http://127.0.0.1:9/v1", vec![]));
    let config = Config::new(std::slice::from_ref(&root), Permission::Read).unwrap();
    let service = AgentService::new(ov_agent::registry().unwrap(), config);
    let model = provider.model.clone();
    let resumed = Host::new(Assistant::resume(service, provider, model, stored), &root);
    let changed = resumed.state().unwrap().changed;
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].path, "log.ovflow.json");
    assert_eq!(changed[0].now, "changed");
    std::fs::remove_file(root.join("log.ovflow.json")).unwrap();
    assert_eq!(resumed.state().unwrap().changed[0].now, "missing");
}

#[test]
fn renaming_exporting_and_deleting_touch_the_conversation_only() {
    let root = project("manage");
    let h = host(
        &root,
        r#"[{"call": {"id": "c1", "name": "list_files", "arguments": {}}}, {"text": "One workflow."}]"#,
        Mode::ReadAndExplain,
    );
    h.send("What is here?".into(), ContextCard::default(), vec![])
        .unwrap();
    wait(&h);
    let store = ConversationStore::of_project(&root);
    store.rename("h1", "  The files of the project  ").unwrap();
    assert_eq!(store.load("h1").unwrap().title, "The files of the project");
    let markdown = store.load("h1").unwrap().export_markdown();
    assert!(markdown.starts_with("# The files of the project"));
    assert!(
        markdown.contains("What is here?") && markdown.contains("list_files"),
        "{markdown}"
    );
    let before: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    store.delete("h1").unwrap();
    assert!(store.list().unwrap().is_empty());
    let after: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(before, after, "nothing else of the project is touched");
    assert!(root.join("log.ovflow.json").exists());
    // Deleting what is not there is no error.
    store.delete("h1").unwrap();
}

#[test]
fn regions_are_pointed_out_only_on_an_image_looked_at_and_change_nothing() {
    let root = project("point");
    for f in [
        "foreground_ratio.ovflow.json",
        "foreground_ratio.ovflow.layout.json",
        "sample.ppm",
    ] {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/foreground-ratio")
            .join(f);
        std::fs::copy(from, root.join(f)).unwrap();
    }
    let mut s = ov_session::Session::new(ov_agent::registry().unwrap());
    s.open(&root.join("foreground_ratio.ovflow.json")).unwrap();
    let run = s.run().unwrap();
    let handle = run
        .node_outputs
        .values()
        .flatten()
        .find_map(|o| o.image.clone())
        .unwrap()
        .handle
        .0;
    let revision = s.revision();
    let session = Arc::new(Mutex::new(s));
    let steps = json!([
        {"call": {"id": "p0", "name": "point_out", "arguments": {"reference": "i1", "shapes": [{"kind": "point", "x": 1, "y": 1}]}}},
        {"call": {"id": "g1", "name": "get_image", "arguments": {"document": "d1", "image": handle}}},
        {"call": {"id": "p1", "name": "point_out", "arguments": {"reference": "i1", "note": "the dark corner",
            "shapes": [{"kind": "rectangle", "x": 0, "y": 0, "width": 2, "height": 2, "label": "dark"}, {"kind": "point", "x": 3, "y": 3}]}}},
        {"call": {"id": "p2", "name": "point_out", "arguments": {"reference": "i1", "shapes": [{"kind": "rectangle", "x": 3, "y": 3, "width": 9, "height": 9}]}}},
        {"text": "There."}
    ]);
    let h = host(&root, &steps.to_string(), Mode::ReadAndExplain);
    h.adopt(Arc::clone(&session)).unwrap();
    h.send("Where is it dark?".into(), ContextCard::default(), vec![])
        .unwrap();
    let (end, events) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    let done: Vec<(String, bool)> = events
        .iter()
        .filter_map(|e| match e {
            AssistantEvent::ToolFinished { id, ok, .. } => Some((id.clone(), *ok)),
            _ => None,
        })
        .collect();
    // Before looking: no such image. Outside the 4×4 image: refused.
    assert_eq!(
        done,
        [
            ("p0".into(), false),
            ("g1".into(), true),
            ("p1".into(), true),
            ("p2".into(), false)
        ]
    );
    let pointed: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            AssistantEvent::PointedOut {
                image,
                shapes,
                note,
                frame,
                ..
            } => Some((*image, shapes.len(), note.clone(), frame.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        pointed,
        [(handle, 2, "the dark corner".to_owned(), "image".to_owned())]
    );
    assert_eq!(
        session.lock().unwrap().revision(),
        revision,
        "nothing changed"
    );
    let stored = ConversationStore::of_project(&root).load("h1").unwrap();
    assert!(stored.entries.iter().any(|e| matches!(e, ov_assistant::conversation::Entry::PointedOut { shapes, .. } if shapes.len() == 2)));
}

#[test]
fn a_number_in_an_answer_is_backed_by_the_result_it_came_from_or_said_unverified() {
    let root = project("claims");
    for f in [
        "foreground_ratio.ovflow.json",
        "foreground_ratio.ovflow.layout.json",
        "sample.ppm",
    ] {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/foreground-ratio")
            .join(f);
        std::fs::copy(from, root.join(f)).unwrap();
    }
    let mut s = ov_session::Session::new(ov_agent::registry().unwrap());
    s.open(&root.join("foreground_ratio.ovflow.json")).unwrap();
    let run = s.run().unwrap();
    let ratio = match &run.report.outputs[&ov_core::InterfaceId::new("ratio").unwrap()].value {
        Some(v) => serde_json::to_value(v).unwrap().as_f64().unwrap(),
        None => panic!("no ratio"),
    };
    let session = Arc::new(Mutex::new(s));
    let said = format!(
        "The dark share is {:.2}; a production line would reject 17.5 % of parts.",
        ratio
    );
    let steps = json!([
        {"call": {"id": "o1", "name": "get_output", "arguments": {"document": "d1", "node": "ratio"}}},
        {"text": said}
    ]);
    let h = host(&root, &steps.to_string(), Mode::ReadAndExplain);
    h.adopt(Arc::clone(&session)).unwrap();
    h.send("What share is dark?".into(), ContextCard::default(), vec![])
        .unwrap();
    let (end, events) = wait(&h);
    assert_eq!(end, TurnEnd::Answered);
    let numbers = events
        .iter()
        .find_map(|e| match e {
            AssistantEvent::AnswerChecked { numbers } => Some(numbers.clone()),
            _ => None,
        })
        .expect("the answer was checked");
    let backed: Vec<(String, Option<String>)> = numbers
        .iter()
        .map(|n| (n.text.clone(), n.call.clone()))
        .collect();
    assert_eq!(
        backed,
        [
            (format!("{ratio:.2}"), Some("o1".into())),
            ("17.5".into(), None)
        ],
        "{numbers:?}"
    );
    // Kept with the answer.
    let stored = ConversationStore::of_project(&root).load("h1").unwrap();
    assert!(stored.entries.iter().any(|e| matches!(e, ov_assistant::conversation::Entry::Assistant { numbers, .. } if numbers.len() == 2)));
}

#[test]
fn a_turn_cut_off_keeps_its_steps_and_resuming_says_what_was_left_undone() {
    let root = project("interrupted");
    let h = host(
        &root,
        r#"[{"call": {"id": "c1", "name": "list_files", "arguments": {}}}, {"hang": true}]"#,
        Mode::ReadAndExplain,
    );
    h.send("What is here?".into(), ContextCard::default(), vec![])
        .unwrap();
    // While the model still works on its answer, the step already taken is on disk.
    let store = ConversationStore::of_project(&root);
    let started = Instant::now();
    let kept = loop {
        if let Ok(c) = store.load("h1")
            && c.entries
                .iter()
                .any(|e| matches!(e, ov_assistant::conversation::Entry::Tool { .. }))
        {
            break c;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the step was not kept"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    // The window closes now: what is on disk is all there is.
    let mut cut = kept.clone();
    cut.entries
        .push(ov_assistant::conversation::Entry::Proposal {
            id: "p1".into(),
            status: "proposed".into(),
        });
    cut.entries
        .push(ov_assistant::conversation::Entry::Approval {
            id: "a1".into(),
            tool: "save_workflow".into(),
            status: "requested".into(),
        });
    cut.entries.push(ov_assistant::conversation::Entry::Tool {
        id: "c2".into(),
        tool: "list_files".into(),
        arguments: json!({}),
        ok: true,
        evidence: ov_assistant::conversation::Evidence::Read,
        summary: "listed".into(),
        result: "{}".into(),
        images: 0,
        revision: None,
    });
    h.cancel();
    wait(&h);
    let provider = Arc::new(MockProvider::new(
        "http://127.0.0.1:9/v1",
        script(r#"[{"text": "Again."}]"#).unwrap(),
    ));
    let config = Config::new(std::slice::from_ref(&root), Permission::Read).unwrap();
    let service = AgentService::new(ov_agent::registry().unwrap(), config);
    let model = provider.model.clone();
    let resumed = Host::new(Assistant::resume(service, provider, model, cut), &root);
    let note = resumed.state().unwrap().resumed.expect("a note");
    assert!(note.interrupted);
    assert_eq!(note.proposals, ["p1"]);
    assert_eq!(note.approvals, ["a1"]);
    // It goes on from there: a new question is answered.
    resumed
        .send("Go on.".into(), ContextCard::default(), vec![])
        .unwrap();
    assert_eq!(wait(&resumed).0, TurnEnd::Answered);
}

#[test]
fn the_workflow_the_person_has_open_changes_only_through_a_proposal_in_every_mode() {
    let root = project("own");
    for mode in [Mode::Suggest, Mode::Interactive, Mode::Experiment] {
        let session = live(&root);
        let base = session.lock().unwrap().revision();
        let before = session.lock().unwrap().workflow().clone();
        let op = json!([{"op": "set_workflow_input", "id": "gain", "input": {"type": "core.int"}}]);
        let steps = json!([
            {"call": {"id": "e1", "name": "edit_workflow", "arguments": {"document": "d1", "expected_revision": base, "operations": op}}},
            {"call": {"id": "s1", "name": "save_workflow", "arguments": {"document": "d1"}}},
            {"call": {"id": "c1", "name": "close_workflow", "arguments": {"document": "d1", "discard_changes": true}}},
            {"call": {"id": "p1", "name": "propose_change", "arguments": {"document": "d1", "expected_revision": base, "summary": "an input", "operations": op}}},
            {"text": "Proposed."}
        ]);
        let h = host(&root, &steps.to_string(), mode);
        h.adopt(Arc::clone(&session)).unwrap();
        h.send("Add an input.".into(), ContextCard::default(), vec![])
            .unwrap();
        let (end, events) = wait(&h);
        assert_eq!(end, TurnEnd::Answered, "{mode:?}");
        let refused: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                AssistantEvent::ToolFinished {
                    id,
                    ok: false,
                    summary,
                    ..
                } => Some(format!("{id}: {summary}")),
                _ => None,
            })
            .collect();
        assert_eq!(refused.len(), 3, "{mode:?}: {refused:?}");
        // Editing and closing point to proposals; saving is the person's
        // (where the mode grants writing at all, it is refused the same way).
        assert!(
            refused[0].contains("propose_change") && refused[2].contains("propose_change"),
            "{refused:?}"
        );
        assert!(
            refused[1].contains("propose_change")
                || refused[1].contains("not available in the mode"),
            "{refused:?}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AssistantEvent::ProposalMade { .. })),
            "{mode:?}"
        );
        // Nothing changed until the person accepts.
        assert_eq!(session.lock().unwrap().workflow(), &before);
        assert_eq!(session.lock().unwrap().revision(), base);
    }
}
