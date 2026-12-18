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
    pub listing: crate::assistant::Listing,
    /// Workflows the conversation read that are not as it read them now:
    /// what it said of them may no longer hold.
    #[serde(default)]
    pub changed: Vec<ChangedReference>,
    /// What the session before this one left undone, when this
    /// conversation was resumed.
    #[serde(default)]
    pub resumed: Option<crate::assistant::ResumeNote>,
}

/// A workflow the conversation read, and how it differs now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ChangedReference {
    /// As the conversation named it, relative to the project.
    pub path: String,
    /// Revision of the document when it was last read.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    /// `changed` (the file's content is another) or `missing`.
    pub now: String,
}

/// The workflows the messages of `conversation` were about, with the last
/// content hash each was read at, against the files under `root` now.
pub fn changed_since(conversation: &Conversation, root: &Path) -> Vec<ChangedReference> {
    let mut last: std::collections::BTreeMap<String, (u64, String)> = Default::default();
    for entry in &conversation.entries {
        let crate::conversation::Entry::User {
            card: Some(card), ..
        } = entry
        else {
            continue;
        };
        let Ok(card) = serde_json::from_str::<ContextCard>(card) else {
            continue;
        };
        if let Some(w) = card.workflow
            && let Some(path) = w.path
            && !w.content_hash.is_empty()
        {
            last.insert(path, (w.revision, w.content_hash));
        }
    }
    last.into_iter()
        .filter_map(|(path, (revision, hash))| {
            let now = match std::fs::read_to_string(root.join(&path)) {
                Err(_) => "missing",
                Ok(text) => match ov_engine::Workflow::from_json(&text)
                    .ok()
                    .and_then(|w| ov_engine::content_hash(&w).ok())
                {
                    Some(h) if h == hash => return None,
                    _ => "changed",
                },
            };
            Some(ChangedReference {
                path,
                revision,
                now: now.into(),
            })
        })
        .collect()
}

#[derive(Default)]
struct Log {
    events: Vec<AssistantEvent>,
    running: bool,
    end: Option<TurnEnd>,
}

/// An image the person points at in the window: one an open document holds
/// (by its handle), whole or a part. The window sends only this; the pixels
/// are read here, as `get_image` reads them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ImageAttachment {
    pub document: String,
    pub image: u64,
    pub region: Option<ImageRegion>,
    /// What the person sees it as: the node and port, or the sample.
    pub label: String,
}

/// A part of an image in its source pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ImageRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The longest side of an attached image, in pixels.
const ATTACHED_DIMENSION: u32 = 1024;

/// How the work of a host is seen elsewhere. The desktop shows one piece of
/// work, from a message until it is answered, the waits for the person's
/// decisions included, as one task of its Task Center. Called on the turn's
/// thread.
pub trait Activity: Send + Sync {
    /// Work begins (`Some`, named) or continues after the person decided
    /// (`None`). `cancel` stops it, from wherever the work is shown.
    fn working(&self, title: Option<&str>, cancel: &CancellationToken);
    fn event(&self, event: &AssistantEvent);
    /// The turn ended. A wait for the person leaves the work open.
    fn ended(&self, end: &TurnEnd);
}

/// The person decides next: the work is not over.
pub fn waits_for_person(end: &TurnEnd) -> bool {
    matches!(
        end,
        TurnEnd::WaitingForApproval { .. } | TurnEnd::WaitingForTransferConsent { .. }
    )
}

pub struct Host {
    assistant: Arc<Mutex<Assistant>>,
    log: Arc<Mutex<Log>>,
    cancel: Mutex<Option<CancellationToken>>,
    store: ConversationStore,
    root: PathBuf,
    activity: Option<Arc<dyn Activity>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How a piece of work is named where it is shown: the start of the message.
fn title_of(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let mut title: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        title.push('…');
    }
    if title.is_empty() {
        "A question".into()
    } else {
        title
    }
}

fn busy() -> ToolError {
    ToolError::new(
        "assistant-busy",
        "the assistant is answering; wait for it or stop it first",
    )
}

impl Host {
    /// `root` is the project folder: conversations are kept in it.
    pub fn new(mut assistant: Assistant, root: &Path) -> Self {
        // Every step saved as it is taken: nothing is lost to a closed window.
        assistant.keep_in(ConversationStore::of_project(root));
        Self {
            assistant: Arc::new(Mutex::new(assistant)),
            log: Arc::default(),
            cancel: Mutex::new(None),
            store: ConversationStore::of_project(root),
            root: root.to_path_buf(),
            activity: None,
        }
    }

    /// Shows the host's work through `activity`.
    pub fn with_activity(mut self, activity: Arc<dyn Activity>) -> Self {
        self.activity = Some(activity);
        self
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
        images: Vec<ImageAttachment>,
    ) -> Result<(), ToolError> {
        let attachments = images
            .iter()
            .map(|i| self.attachment(i))
            .collect::<Result<Vec<_>, _>>()?;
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
        let title = title_of(&text);
        self.begin(Some(title), move |a, cancel, sink| {
            a.turn(&text, &card, attachments, cancel, sink)
        })
    }

    /// The pixels of an image the person attached, with what they show.
    fn attachment(&self, image: &ImageAttachment) -> Result<Attachment, ToolError> {
        let mut args = serde_json::json!({
            "document": image.document,
            "image": image.image,
            "max_dimension": ATTACHED_DIMENSION,
        });
        if let Some(r) = image.region {
            args["region"] = serde_json::to_value(r).unwrap_or_default();
        }
        let read = self.idle()?.service().image_for_person(args)?;
        let png = read
            .images
            .into_iter()
            .next()
            .ok_or_else(|| ToolError::new("unreadable-image", "the image gave no picture"))?;
        let mapping = &read.json["mapping"];
        let part = image.region.map_or_else(String::new, |r| {
            format!(
                ", the part at ({}, {}) of {}×{}",
                r.x, r.y, r.width, r.height
            )
        });
        Ok(Attachment {
            reference: format!(
                "{} (image {} of {}{part}; kept as `{}`, which `get_image` shows again later; mapping {})",
                image.label,
                image.image,
                image.document,
                read.json["reference"].as_str().unwrap_or("?"),
                mapping
            ),
            media_type: "image/png".into(),
            data_base64: png.base64,
        })
    }

    /// Continues after the person decided on an approval or gave consent.
    pub fn proceed(&self) -> Result<(), ToolError> {
        self.begin(None, |a, cancel, sink| a.resume_turn(cancel, sink))
    }

    fn begin(
        &self,
        title: Option<String>,
        work: impl FnOnce(&mut Assistant, &CancellationToken, &mut dyn FnMut(AssistantEvent)) -> TurnEnd
        + Send
        + 'static,
    ) -> Result<(), ToolError> {
        let mut log = lock(&self.log);
        if log.running {
            return Err(busy());
        }
        // Work that waited for the person goes on under the same token: it is
        // stopped as one, wherever it is shown.
        let waited = log.end.as_ref().is_some_and(waits_for_person);
        log.events.clear();
        log.end = None;
        log.running = true;
        drop(log);
        let cancel = {
            let mut held = lock(&self.cancel);
            match held.as_ref() {
                Some(c) if waited && title.is_none() && !c.is_cancelled() => c.clone(),
                _ => {
                    let c = CancellationToken::new();
                    *held = Some(c.clone());
                    c
                }
            }
        };
        let assistant = Arc::clone(&self.assistant);
        let events = Arc::clone(&self.log);
        let store = self.store.clone();
        let activity = self.activity.clone();
        std::thread::spawn(move || {
            if let Some(activity) = &activity {
                activity.working(title.as_deref(), &cancel);
            }
            let mut a = lock(&assistant);
            let end = work(&mut a, &cancel, &mut |e| {
                if let Some(activity) = &activity {
                    activity.event(&e);
                }
                lock(&events).events.push(e);
            });
            // A conversation that cannot be saved is said, not lost silently.
            if let Err(e) = store.save(a.conversation()) {
                lock(&events).events.push(AssistantEvent::Notice {
                    text: format!("the conversation could not be saved: {e}"),
                });
            }
            drop(a);
            if let Some(activity) = &activity {
                activity.ended(&end);
            }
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

    /// Stops the turn in progress; it ends with `Cancelled`. Work that waits
    /// for the person ends too.
    pub fn cancel(&self) {
        if let Some(c) = lock(&self.cancel).as_ref() {
            c.cancel();
        }
        let mut log = lock(&self.log);
        if !log.running && log.end.as_ref().is_some_and(waits_for_person) {
            log.end = Some(TurnEnd::Cancelled);
            drop(log);
            if let Some(activity) = &self.activity {
                activity.ended(&TurnEnd::Cancelled);
            }
        }
    }

    pub fn state(&self) -> Result<HostState, ToolError> {
        let a = self.idle()?;
        let mut state = state_of(&a);
        state.changed = changed_since(a.conversation(), &self.root);
        Ok(state)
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

    /// What the workflow with the proposal would give, run on a copy.
    pub fn try_proposal(&self, proposal: &str) -> Result<Proposal, ToolError> {
        self.idle()?.try_proposal(proposal)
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

    /// No remote model from now on (a project's policy changed). Only ever
    /// closes: opening again takes a new conversation.
    pub fn forbid_remote(&self) -> Result<(), ToolError> {
        self.idle()?.forbid_remote(true);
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
        listing: a.listing(),
        changed: vec![],
        resumed: a.resumed.clone(),
    }
}

/// The provider the person configured, as kept in the application's
/// settings. No secret: the key is in the platform's credential store under
/// the endpoint's name, and only whether there is one is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ProviderSettings {
    /// The protocol the address speaks.
    #[serde(default)]
    pub kind: ProviderKind,
    /// The base address, e.g. `http://127.0.0.1:11434/v1`.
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
    /// What the person said about the model where the address says
    /// nothing; what the address says takes precedence.
    #[serde(default)]
    pub declared: crate::Capabilities,
    /// Prices per token the person entered where the address lists none.
    #[serde(default)]
    pub declared_prices: crate::provider::Prices,
}

/// The protocols OpenVision speaks with a model provider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    /// Chat completions: OpenAI, OpenRouter and local servers.
    #[default]
    OpenaiCompatible,
    /// The Messages API.
    Anthropic,
    /// generateContent.
    Gemini,
}

impl ProviderSettings {
    /// The chosen model as the assistant uses it: what the address said,
    /// and what the person declared where it said nothing. Never the other
    /// way round.
    pub fn effective_model(&self) -> Option<crate::ModelInfo> {
        let mut model = self.model.clone()?;
        let (c, d) = (&mut model.capabilities, &self.declared);
        c.image_input = c.image_input.or(d.image_input);
        c.tool_calls = c.tool_calls.or(d.tool_calls);
        c.parallel_tool_calls = c.parallel_tool_calls.or(d.parallel_tool_calls);
        c.streaming = c.streaming.or(d.streaming);
        c.prompt_cache = c.prompt_cache.or(d.prompt_cache);
        c.context_length = c.context_length.or(d.context_length);
        c.output_limit = c.output_limit.or(d.output_limit);
        let (p, d) = (&mut model.prices, &self.declared_prices);
        p.input = p.input.or(d.input);
        p.output = p.output.or(d.output);
        p.cached_input = p.cached_input.or(d.cached_input);
        p.cache_write = p.cache_write.or(d.cache_write);
        Some(model)
    }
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
