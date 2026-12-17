//! The assistant inside an application (ADR 0089): a turn runs on a thread
//! of its own while the window reads its events by number, the person's
//! documents are adopted rather than copied, and the conversation is saved
//! after every turn and every decision. Hosts (the desktop) only pass
//! requests on; everything here has a headless test.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ov_agent::{SharedSession, ToolError};
use ov_core::CancellationToken;
use serde::{Deserialize, Serialize};

use crate::assistant::Attachment;
use crate::context::ContextCard;
use crate::conversation::{Conversation, ConversationStore};
use crate::transfer::TransferKind;
use crate::{Assistant, AssistantEvent, Mode, Proposal, TurnEnd};

/// What the window reads while a turn runs, from the number it has seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Progress {
    /// The events after the number asked for.
    pub events: Vec<AssistantEvent>,
    /// The number to ask from next time.
    pub next: u32,
    pub running: bool,
    /// How the last turn ended, once it has.
    pub end: Option<TurnEnd>,
}

/// Where the conversation stands, for the window to draw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct HostState {
    pub conversation: Conversation,
    pub mode: Mode,
    pub proposals: Vec<Proposal>,
    pub running: bool,
    /// Whether the model takes images (`None`: unknown).
    pub image_input: Option<bool>,
    pub transfer: crate::transfer::TransferClass,
    pub consented: Vec<TransferKind>,
    pub spent: crate::budget::Spent,
    pub limits: crate::budget::Limits,
}

#[derive(Default)]
struct Log {
    events: Vec<AssistantEvent>,
    running: bool,
    end: Option<TurnEnd>,
}

pub struct Host {
    assistant: Arc<Mutex<Assistant>>,
    log: Arc<Mutex<Log>>,
    cancel: Mutex<Option<CancellationToken>>,
    store: ConversationStore,
    root: PathBuf,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn busy() -> ToolError {
    ToolError::new(
        "assistant-busy",
        "the assistant is answering; wait for it or stop it first",
    )
}

impl Host {
    /// `root` is the project folder: conversations are kept in it.
    pub fn new(assistant: Assistant, root: &Path) -> Self {
        Self {
            assistant: Arc::new(Mutex::new(assistant)),
            log: Arc::default(),
            cancel: Mutex::new(None),
            store: ConversationStore::of_project(root),
            root: root.to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn store(&self) -> &ConversationStore {
        &self.store
    }

    /// The assistant, unless a turn holds it.
    fn idle(&self) -> Result<MutexGuard<'_, Assistant>, ToolError> {
        if lock(&self.log).running {
            return Err(busy());
        }
        self.assistant.try_lock().map_err(|_| busy())
    }

    /// Makes a document the person has open known to the tools; the same
    /// session again gives the same number.
    pub fn adopt(&self, session: SharedSession) -> Result<String, ToolError> {
        self.idle()?.service().adopt(session)
    }

    /// Starts a turn on a thread of its own; its events are read with
    /// [`Host::progress`].
    pub fn send(
        &self,
        text: String,
        mut card: ContextCard,
        attachments: Vec<Attachment>,
    ) -> Result<(), ToolError> {
        // What the card says of the workflow comes from the document itself.
        if let Some(w) = card.workflow.as_mut() {
            let brief = self.idle()?.service().brief(&w.document).ok_or_else(|| {
                ToolError::new(
                    "unknown-document",
                    format!("no open document `{}`", w.document),
                )
            })?;
            w.path = brief.path;
            w.revision = brief.revision;
            w.content_hash = brief.content_hash;
            w.errors = brief.errors;
            w.warnings = brief.warnings;
        }
        self.begin(move |a, cancel, sink| a.turn(&text, &card, attachments, cancel, sink))
    }

    /// Continues after the person decided on an approval or gave consent.
    pub fn proceed(&self) -> Result<(), ToolError> {
        self.begin(|a, cancel, sink| a.resume_turn(cancel, sink))
    }

    fn begin(
        &self,
        work: impl FnOnce(&mut Assistant, &CancellationToken, &mut dyn FnMut(AssistantEvent)) -> TurnEnd
        + Send
        + 'static,
    ) -> Result<(), ToolError> {
        let mut log = lock(&self.log);
        if log.running {
            return Err(busy());
        }
        log.events.clear();
        log.end = None;
        log.running = true;
        drop(log);
        let cancel = CancellationToken::new();
        *lock(&self.cancel) = Some(cancel.clone());
        let assistant = Arc::clone(&self.assistant);
        let events = Arc::clone(&self.log);
        let store = self.store.clone();
        std::thread::spawn(move || {
            let mut a = lock(&assistant);
            let end = work(&mut a, &cancel, &mut |e| {
                lock(&events).events.push(e);
            });
            // A conversation that cannot be saved is said, not lost silently.
            if let Err(e) = store.save(a.conversation()) {
                lock(&events).events.push(AssistantEvent::Notice {
                    text: format!("the conversation could not be saved: {e}"),
                });
            }
            drop(a);
            let mut log = lock(&events);
            log.end = Some(end);
            log.running = false;
        });
        Ok(())
    }

    pub fn progress(&self, after: u32) -> Progress {
        let log = lock(&self.log);
        let from = (after as usize).min(log.events.len());
        Progress {
            events: log.events[from..].to_vec(),
            next: log.events.len() as u32,
            running: log.running,
            end: log.end.clone(),
        }
    }

    /// Stops the turn in progress; it ends with `Cancelled`.
    pub fn cancel(&self) {
        if let Some(c) = lock(&self.cancel).as_ref() {
            c.cancel();
        }
    }

    pub fn state(&self) -> Result<HostState, ToolError> {
        let a = self.idle()?;
        Ok(state_of(&a))
    }

    fn saved<T>(&self, a: &Assistant, value: T) -> Result<T, ToolError> {
        self.store
            .save(a.conversation())
            .map_err(|e| ToolError::new("conversation-not-saved", e.to_string()))?;
        Ok(value)
    }

    pub fn accept(&self, proposal: &str) -> Result<Proposal, ToolError> {
        let mut a = self.idle()?;
        let accepted = a.accept_proposal(proposal);
        // A stale proposal is recorded as such before the error is given.
        let _ = self.store.save(a.conversation());
        accepted
    }

    pub fn reject(&self, proposal: &str) -> Result<(), ToolError> {
        let mut a = self.idle()?;
        a.reject_proposal(proposal)?;
        self.saved(&a, ())
    }

    /// The person's decision on an approval request. A granted one is
    /// carried out when the conversation continues.
    pub fn decide(&self, request: &str, grant: bool) -> Result<(), ToolError> {
        let mut a = self.idle()?;
        a.decide_approval(request, grant)
            .map_err(|e| ToolError::new("unknown-approval", e))?;
        self.saved(&a, ())
    }

    pub fn consent(&self, kinds: &[TransferKind]) -> Result<(), ToolError> {
        let mut a = self.idle()?;
        for k in kinds {
            a.consent(*k);
        }
        Ok(())
    }

    pub fn set_mode(&self, mode: Mode) -> Result<(), ToolError> {
        let mut a = self.idle()?;
        a.set_mode(mode);
        self.saved(&a, ())
    }

    pub fn rename(&self, title: &str) -> Result<(), ToolError> {
        let mut a = self.idle()?;
        a.conversation_mut().title = title.to_owned();
        self.saved(&a, ())
    }
}

fn state_of(a: &Assistant) -> HostState {
    let info = a.provider_info();
    HostState {
        conversation: a.conversation().clone(),
        mode: a.mode(),
        proposals: a.proposals().cloned().collect(),
        running: false,
        image_input: a.model().capabilities.image_input,
        transfer: info.transfer,
        consented: a.consented(),
        spent: a.spent.clone(),
        limits: a.limits.clone(),
    }
}

/// The provider the person configured, as kept in the application's
/// settings. No secret: the key is in the platform's credential store under
/// the endpoint's name, and only whether there is one is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ProviderSettings {
    /// An OpenAI-compatible base address, e.g. `http://127.0.0.1:11434/v1`.
    pub endpoint: String,
    /// The model chosen, with what discovery or the person said about it.
    pub model: Option<crate::ModelInfo>,
    /// Mark cache breakpoints in requests (for endpoints that take them).
    #[serde(default)]
    pub cache_breakpoints: bool,
    /// Fields added to every request body (an endpoint's own options).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub extra_body: Option<serde_json::Value>,
    #[serde(default)]
    pub limits: crate::budget::Limits,
    /// The project allows no remote provider.
    #[serde(default)]
    pub remote_forbidden: bool,
}

/// The settings as the window shows them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ProviderView {
    pub settings: Option<ProviderSettings>,
    pub has_key: bool,
    pub transfer: Option<crate::transfer::TransferClass>,
    /// A scripted fixture answers instead of a model (graphical CI only).
    pub fixture: bool,
}
