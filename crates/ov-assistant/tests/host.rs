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
