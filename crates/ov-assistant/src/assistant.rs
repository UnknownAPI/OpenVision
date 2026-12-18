//! The conversation loop: a person's message, the model's answer, the
//! tool calls it makes through the agent tools, until it answers without
//! calls, waits for the person, fails or is cancelled.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ov_agent::tools::ToolSpec;
use ov_agent::{AgentService, Permission, ToolError};
use ov_core::CancellationToken;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::approval::{ApprovalRequest, Approvals};
use crate::budget::{Limits, Spent, ceiling};
use crate::context::{ContextCard, Shape, Strategy, shape};
use crate::conversation::{Conversation, Entry, Evidence, RESULT_LIMIT, bounded};
use crate::mode::Mode;
use crate::proposal::{Proposal, ProposalStatus};
use crate::provider::{
    ErrorKind, Message, ModelInfo, ModelProvider, Part, ProviderError, Request, Role, StreamEvent,
    ToolCall, ToolDefinition, Usage,
};
use crate::transfer::{Transfer, TransferClass, TransferGate, TransferKind};

/// The tool the assistant adds for proposals.
pub const PROPOSE: &str = "propose_change";
/// Points at regions of an image the assistant looked at, for the person.
pub const POINT: &str = "point_out";

/// A region or point the assistant points out, in the source pixels of the
/// image (its frame is the image's).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct PointedShape {
    /// `rectangle` (x, y, width, height) or `point` (x, y).
    pub kind: String,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub label: String,
}
/// The longest tool result text the model receives.
pub const MODEL_RESULT_LIMIT: usize = 16_000;
/// How long an approval request stays valid, in seconds.
pub const APPROVAL_LIFETIME: u64 = 15 * 60;

const SYSTEM: &str = include_str!("system.md");

/// The tool listing may take at most this share (one in four) of a model's
/// context; a larger one is listed by group.
const LISTING_SHARE: u64 = 4;

/// How the tools are listed to the model (spec section 10): all at once,
/// which keeps the prefix of every request the same and cacheable, or by
/// group when all of them would crowd the model's context. The groups grow
/// only when the model asks (`use_tools`), and the window says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Listing {
    pub all: bool,
    /// The groups listed when not all are.
    pub groups: Vec<String>,
    /// The length of the full listing, in characters (an upper bound of
    /// its tokens).
    pub full_chars: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the window shows while a turn runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssistantEvent {
    TextDelta {
        text: String,
    },
    ToolStarted {
        id: String,
        tool: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        arguments: Value,
    },
    ToolFinished {
        id: String,
        tool: String,
        ok: bool,
        evidence: Evidence,
        summary: String,
        revision: Option<u64>,
    },
    /// The numbers of the answer just given, each with what backs it.
    AnswerChecked {
        numbers: Vec<crate::claims::NumberCheck>,
    },
    /// Regions shown on an image (`point_out`).
    PointedOut {
        reference: String,
        /// The document and image handle the reference stands for, so that
        /// the window draws them over the same image.
        document: String,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        image: u64,
        frame: String,
        shapes: Vec<PointedShape>,
        note: String,
    },
    ProposalMade {
        proposal: Proposal,
    },
    ApprovalRequested {
        request: ApprovalRequest,
    },
    TransferConsentRequired {
        kinds: Vec<TransferKind>,
    },
    Usage {
        request: Usage,
        total: Usage,
    },
    /// Something the person should know that is not an answer.
    Notice {
        text: String,
    },
    Error {
        code: String,
        message: String,
    },
}

/// How a turn ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum TurnEnd {
    Answered,
    /// A consequential call waits for the person's approval.
    WaitingForApproval {
        id: String,
    },
    /// A remote request waits for consent to send these kinds.
    WaitingForTransferConsent {
        kinds: Vec<TransferKind>,
    },
    /// The steps of one turn were used.
    StepLimit,
    Cancelled,
    Failed {
        code: String,
        message: String,
    },
}

/// What a conversation that is resumed left undone when its session ended:
/// a turn that did not finish, proposals not decided, approvals not given.
/// Proposals and approvals belong to the session that made them (they name
/// its documents and revisions), so they cannot be accepted any more.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ResumeNote {
    /// The last turn ended without an answer (the application closed).
    pub interrupted: bool,
    pub proposals: Vec<String>,
    pub approvals: Vec<String>,
}

impl ResumeNote {
    fn of(conversation: &Conversation) -> Option<Self> {
        let mut proposals: BTreeMap<&str, &str> = BTreeMap::new();
        let mut approvals: BTreeMap<&str, &str> = BTreeMap::new();
        for e in &conversation.entries {
            match e {
                Entry::Proposal { id, status } => {
                    proposals.insert(id, status);
                }
                Entry::Approval { id, status, .. } => {
                    approvals.insert(id, status);
                }
                _ => {}
            }
        }
        let note = ResumeNote {
            interrupted: matches!(
                conversation.entries.last(),
                Some(Entry::User { .. } | Entry::Tool { .. })
            ),
            proposals: proposals
                .into_iter()
                .filter(|(_, s)| *s == "proposed")
                .map(|(id, _)| id.to_owned())
                .collect(),
            approvals: approvals
                .into_iter()
                .filter(|(_, s)| *s == "requested")
                .map(|(id, _)| id.to_owned())
                .collect(),
        };
        (note != ResumeNote::default()).then_some(note)
    }
}

/// Settings the person or host chooses.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Settings {
    /// Model requests per turn.
    pub max_steps: u32,
    pub max_output_tokens: u32,
    /// Attempts of a model request after a network failure or rate limit.
    pub retries: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_steps: 24,
            max_output_tokens: 4096,
            retries: 2,
        }
    }
}

/// An image the person attached, with what it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Attachment {
    pub reference: String,
    pub media_type: String,
    pub data_base64: String,
}

pub struct Assistant {
    service: AgentService,
    provider: Arc<dyn ModelProvider>,
    model: ModelInfo,
    mode: Mode,
    pub limits: Limits,
    pub spent: Spent,
    pub settings: Settings,
    approvals: Approvals,
    gate: TransferGate,
    proposals: BTreeMap<String, Proposal>,
    conversation: Conversation,
    history: Vec<Message>,
    /// The tool each call id named.
    calls: BTreeMap<String, String>,
    /// Ids of consequential calls carried out: never twice.
    executed: BTreeSet<String>,
    next_proposal: u64,
    /// Where each step is saved as it happens, so that an application that
    /// closes or fails during a turn loses no step already taken.
    keep: Option<crate::conversation::ConversationStore>,
    /// What an earlier session left undone, said once on resuming.
    pub resumed: Option<ResumeNote>,
    /// The length of the full tool listing, and whether tools are listed by group.
    full_listing: u64,
    grouped: bool,
    started: Instant,
}

impl Assistant {
    /// A new conversation. The service's grant is set from `mode`.
    pub fn new(
        mut service: AgentService,
        provider: Arc<dyn ModelProvider>,
        model: ModelInfo,
        mode: Mode,
        conversation_id: &str,
    ) -> Self {
        let (profile, training) = mode.grant();
        service.set_grant(profile, training);
        let mut conversation = Conversation::new(conversation_id, mode, now());
        conversation.provider = Some(provider.info());
        conversation.model = Some(model.id.clone());
        let mut assistant = Self {
            service,
            provider,
            model,
            mode,
            limits: Limits::default(),
            spent: Spent::default(),
            settings: Settings {
                max_steps: Self::steps_for(mode),
                ..Settings::default()
            },
            approvals: Approvals::default(),
            gate: TransferGate::default(),
            proposals: BTreeMap::new(),
            conversation,
            history: vec![],
            calls: BTreeMap::new(),
            executed: BTreeSet::new(),
            next_proposal: 0,
            keep: None,
            resumed: None,
            full_listing: 0,
            grouped: false,
            started: Instant::now(),
        };
        assistant.plan_listing();
        assistant
    }

    /// Chooses how tools are listed: all of them unless they would take
    /// more than a quarter of the model's context, or, with the context
    /// unknown, unless the model runs on this computer (where small contexts
    /// are common). Decided once per mode, so the listing stays the same.
    fn plan_listing(&mut self) {
        self.service.set_progressive_tools(false);
        let full = serde_json::to_string(&self.tool_definitions()).map_or(0, |s| s.len()) as u64;
        let by_group = match self.model.capabilities.context_length {
            Some(context) => full.saturating_mul(LISTING_SHARE) > context,
            None => self.provider.info().transfer == TransferClass::Local,
        };
        self.service.set_progressive_tools(by_group);
        self.grouped = by_group;
        self.full_listing = full;
    }

    pub fn listing(&self) -> Listing {
        Listing {
            all: !self.grouped,
            groups: if self.grouped {
                self.service.listed_groups()
            } else {
                vec![]
            },
            full_chars: self.full_listing,
        }
    }

    /// Continues a stored conversation: the history is rebuilt from its
    /// entries, without images (their pixels were never stored).
    pub fn resume(
        service: AgentService,
        provider: Arc<dyn ModelProvider>,
        model: ModelInfo,
        conversation: Conversation,
    ) -> Self {
        let mut assistant = Self::new(
            service,
            provider,
            model,
            conversation.mode,
            &conversation.id,
        );
        // Each model answer is an `Assistant` entry, followed by the entries
        // of its calls: the messages are rebuilt in that order.
        for entry in &conversation.entries {
            match entry {
                Entry::User { text, .. } => assistant.history.push(Message::user(text.clone())),
                Entry::Assistant { text, .. } => assistant.history.push(Message {
                    role: Role::Assistant,
                    parts: vec![Part::Text { text: text.clone() }],
                    tool_calls: vec![],
                    tool_call_id: None,
                }),
                Entry::Tool {
                    id,
                    tool,
                    arguments,
                    result,
                    ..
                } => {
                    let call = ToolCall {
                        id: id.clone(),
                        name: tool.clone(),
                        arguments: arguments.clone(),
                    };
                    if let Some(last) = assistant
                        .history
                        .iter_mut()
                        .rev()
                        .find(|m| m.role == Role::Assistant)
                    {
                        last.tool_calls.push(call);
                    }
                    assistant.calls.insert(id.clone(), tool.clone());
                    assistant.executed.insert(id.clone());
                    assistant
                        .history
                        .push(tool_message(id, result.clone(), vec![]));
                }
                _ => {}
            }
        }
        assistant.resumed = ResumeNote::of(&conversation);
        assistant.conversation = conversation;
        assistant
    }

    /// Saves the conversation after every step, not only after a turn.
    pub fn keep_in(&mut self, store: crate::conversation::ConversationStore) {
        self.keep = Some(store);
    }

    /// The conversation as far as it went, kept where `keep_in` says. A
    /// failure is said by the save at the end of the turn.
    fn checkpoint(&self) {
        if let Some(store) = &self.keep {
            let _ = store.save(&self.conversation);
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The person's choice of mode; no tool reaches it.
    /// Model requests one turn may make: engineering in Experiment mode is
    /// long work, bounded by the person's limits of money, calls and time;
    /// a question in the other modes is short.
    pub fn steps_for(mode: Mode) -> u32 {
        if mode == Mode::Experiment { 120 } else { 24 }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.settings.max_steps = Self::steps_for(mode);
        self.mode = mode;
        let (profile, training) = mode.grant();
        self.service.set_grant(profile, training);
        self.conversation.mode = mode;
        self.plan_listing();
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    pub fn conversation_mut(&mut self) -> &mut Conversation {
        &mut self.conversation
    }

    pub fn service(&mut self) -> &mut AgentService {
        &mut self.service
    }

    pub fn model(&self) -> &ModelInfo {
        &self.model
    }

    pub fn provider_info(&self) -> crate::provider::ProviderInfo {
        self.provider.info()
    }

    /// What the person agreed may be sent to a remote provider.
    pub fn consented(&self) -> Vec<TransferKind> {
        self.gate.consented()
    }

    pub fn proposals(&self) -> impl Iterator<Item = &Proposal> {
        self.proposals.values()
    }

    pub fn transfers(&self) -> &[Transfer] {
        &self.gate.sent
    }

    /// The person's consent to send `kind` to a remote provider.
    pub fn consent(&mut self, kind: TransferKind) {
        self.gate.consent(kind);
    }

    /// The project forbids remote providers.
    pub fn forbid_remote(&mut self, forbidden: bool) {
        self.gate.remote_forbidden = forbidden;
    }

    /// The person's decision on an approval request, from the window.
    pub fn decide_approval(&mut self, id: &str, grant: bool) -> Result<(), String> {
        self.approvals
            .decide(id, grant, now())
            .map_err(|e| e.to_string())?;
        self.conversation.entries.push(Entry::Approval {
            id: id.to_owned(),
            tool: String::new(),
            status: if grant { "granted" } else { "rejected" }.into(),
        });
        Ok(())
    }

    fn specs(&self) -> Vec<ToolSpec> {
        self.service.tools()
    }

    /// The tools the model is given: those of the grant, and proposals from
    /// the suggest mode on. None for a model that is not known to call
    /// tools. The list does not change within a mode, so that a provider's
    /// cache of the prefix stays valid.
    pub fn tool_definitions(&self) -> Vec<ToolDefinition> {
        if self.model.capabilities.tool_calls != Some(true) {
            return vec![];
        }
        let mut tools: Vec<ToolDefinition> = self
            .specs()
            .into_iter()
            .map(|s| ToolDefinition {
                name: s.name,
                description: s.description,
                parameters: s.input_schema,
            })
            .collect();
        tools.push(ToolDefinition {
            name: POINT.into(),
            description: "Shows the person regions or points on an image you looked at with `get_image`, by the `reference` it gave (`i1`, …), in that image's source pixels: to say where a defect, an edge or a part is. Nothing changes; the person sees the shapes over the image. To make a region part of the workflow, propose it with `propose_change`.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "reference": {"type": "string", "description": "`i1`, … from `get_image`."},
                    "shapes": {"type": "array", "minItems": 1, "maxItems": 20, "items": {
                        "type": "object",
                        "properties": {
                            "kind": {"type": "string", "enum": ["rectangle", "point"]},
                            "x": {"type": "number"}, "y": {"type": "number"},
                            "width": {"type": "number"}, "height": {"type": "number"},
                            "label": {"type": "string"}
                        },
                        "required": ["kind", "x", "y"]
                    }},
                    "note": {"type": "string", "description": "What the shapes show, in one sentence."}
                },
                "required": ["reference", "shapes"]
            }),
        });
        if self.mode.proposes() {
            tools.push(ToolDefinition {
                name: PROPOSE.into(),
                description: "Proposes a change to an open workflow for the person to accept or reject: the edit commands (as `edit_workflow` takes them) are checked on a copy, and the person sees the semantic difference, the diagnostics and whether the result runs. Nothing changes until the person accepts. Give the document, the revision you read it at, the operations and a one-sentence summary.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "document": {"type": "string"},
                        "expected_revision": {"type": "integer", "minimum": 0},
                        "operations": {"type": "array", "items": {"type": "object"}},
                        "summary": {"type": "string"}
                    },
                    "required": ["document", "expected_revision", "operations", "summary"]
                }),
            });
        }
        tools
    }

    fn system_text(&self) -> String {
        let transfer = match self.provider.info().transfer {
            TransferClass::Local => "This model runs on this computer.",
            TransferClass::Remote => {
                "This model runs elsewhere: only what the person consented to is sent."
            }
        };
        let images = match self.model.capabilities.image_input {
            Some(true) => "You receive images where a tool returns them.",
            _ => {
                "This model is not known to take images: you receive none, and must not describe pixels you have not seen."
            }
        };
        format!(
            "{SYSTEM}\n\nMode: {} — you may {}\n{transfer} {images}",
            self.mode.name(),
            self.mode.allows()
        )
    }

    /// The person's message, then the loop.
    pub fn turn(
        &mut self,
        text: &str,
        card: &ContextCard,
        attachments: Vec<Attachment>,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(AssistantEvent),
    ) -> TurnEnd {
        let rendered = card.render();
        let mut parts = vec![Part::Text {
            text: format!("{text}\n\n<context kind=\"data\">{rendered}</context>"),
        }];
        let references: Vec<String> = attachments.iter().map(|a| a.reference.clone()).collect();
        if !attachments.is_empty() {
            if self.model.capabilities.image_input == Some(true) {
                for a in attachments {
                    parts.push(Part::Text {
                        text: format!("Attached image: {}", a.reference),
                    });
                    parts.push(Part::Image {
                        media_type: a.media_type,
                        data_base64: a.data_base64,
                        reference: a.reference,
                    });
                }
            } else {
                sink(AssistantEvent::Notice {
                    text:
                        "This model is not known to take images: the attached images were not sent."
                            .into(),
                });
                parts.push(Part::Text {
                    text: format!(
                        "The person attached images that this model cannot receive: {}",
                        references.join(", ")
                    ),
                });
            }
        }
        if self.conversation.entries.is_empty() {
            self.conversation.title = text.chars().take(60).collect::<String>().trim().to_owned();
        }
        self.conversation.entries.push(Entry::User {
            text: text.to_owned(),
            attachments: references,
            card: Some(rendered),
        });
        self.checkpoint();
        self.history.push(Message {
            role: Role::User,
            parts,
            tool_calls: vec![],
            tool_call_id: None,
        });
        self.run(cancel, sink)
    }

    /// Goes on after the person answered what the turn waited for.
    /// Continues a turn after the person decided. What they granted is
    /// carried out first, exactly as asked for and approved: waiting for the
    /// model to ask again would leave an approval unused and the person's
    /// decision without effect.
    pub fn resume_turn(
        &mut self,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(AssistantEvent),
    ) -> TurnEnd {
        for request in self.approvals.granted(now()) {
            let call = ToolCall {
                id: format!("{}-approved", request.id),
                name: request.tool.clone(),
                arguments: request.arguments.clone(),
            };
            self.history.push(Message {
                role: Role::Assistant,
                parts: vec![Part::Text {
                    text: format!(
                        "The person approved {} ({}); it is carried out now.",
                        request.tool, request.id
                    ),
                }],
                tool_calls: vec![call.clone()],
                tool_call_id: None,
            });
            if let Some(waiting) = self.execute(call, cancel, sink) {
                return TurnEnd::WaitingForApproval { id: waiting };
            }
        }
        self.run(cancel, sink)
    }

    fn kinds(&self, request: &Request) -> BTreeSet<TransferKind> {
        let mut kinds = BTreeSet::from([TransferKind::ProjectText]);
        for message in &request.messages {
            if message.images() > 0 {
                kinds.insert(TransferKind::Image);
            }
            if let Some(tool) = message
                .tool_call_id
                .as_ref()
                .and_then(|id| self.calls.get(id))
            {
                if tool.starts_with("data_") || tool.starts_with("train_") {
                    kinds.insert(TransferKind::DatasetStatistics);
                } else if tool.contains("workflow") || tool == PROPOSE || tool == "describe" {
                    kinds.insert(TransferKind::WorkflowStructure);
                }
            }
        }
        kinds
    }

    fn fail(
        &mut self,
        code: &str,
        message: String,
        sink: &mut dyn FnMut(AssistantEvent),
    ) -> TurnEnd {
        self.conversation.entries.push(Entry::Error {
            code: code.to_owned(),
            message: message.clone(),
        });
        sink(AssistantEvent::Error {
            code: code.to_owned(),
            message: message.clone(),
        });
        self.conversation.updated = now();
        if code == ErrorKind::Cancelled.code() {
            return TurnEnd::Cancelled;
        }
        TurnEnd::Failed {
            code: code.to_owned(),
            message,
        }
    }

    fn run(&mut self, cancel: &CancellationToken, sink: &mut dyn FnMut(AssistantEvent)) -> TurnEnd {
        let info = self.provider.info();
        let strategy = if self.model.capabilities.prompt_cache == Some(true) {
            Strategy::StablePrefix
        } else {
            Strategy::Minimal
        };
        let shape_ = Shape::for_model(self.model.capabilities.context_length, strategy);
        let mut nudged = false;
        for _ in 0..self.settings.max_steps {
            if cancel.is_cancelled() {
                return self.fail("cancelled", "cancelled by the person".into(), sink);
            }
            if info.transfer == TransferClass::Remote && self.gate.remote_forbidden {
                return self.fail(
                    "transfer-consent",
                    "this project allows no remote model; choose a local one".into(),
                    sink,
                );
            }
            shape(&mut self.history, &shape_);
            let breakpoints = match strategy {
                Strategy::StablePrefix => vec![self.history.len().saturating_sub(1)],
                Strategy::Minimal => vec![],
            };
            let request = Request {
                model: self.model.id.clone(),
                system: self.system_text(),
                messages: self.history.clone(),
                tools: self.tool_definitions(),
                max_output_tokens: self.settings.max_output_tokens,
                cache_breakpoints: breakpoints,
            };
            let kinds = self.kinds(&request);
            let missing = self.gate.missing(info.transfer, &kinds);
            if !missing.is_empty() {
                sink(AssistantEvent::TransferConsentRequired {
                    kinds: missing.clone(),
                });
                return TurnEnd::WaitingForTransferConsent { kinds: missing };
            }
            self.spent.seconds = self.started.elapsed().as_secs();
            let most = ceiling(&request, &self.model.prices);
            if let Some(why) = self.limits.refuse(&self.spent, &most) {
                return self.fail("budget", why, sink);
            }
            let completion = match self.send(&request, cancel, sink) {
                Ok(c) => c,
                Err(e) => return self.fail(e.kind.code(), e.message, sink),
            };
            self.spent.requests += 1;
            let usage = self.priced(completion.usage.clone());
            self.spent.usage.add(&usage);
            self.conversation.usage.add(&usage);
            sink(AssistantEvent::Usage {
                request: usage,
                total: self.spent.usage.clone(),
            });
            let transfer = Transfer {
                endpoint: info.endpoint.clone(),
                kinds: kinds.into_iter().collect(),
                images: request.messages.iter().map(Message::images).sum(),
                characters: most.input_tokens as usize,
            };
            self.gate.record(transfer.clone());
            self.conversation.transfers.push(transfer);
            self.history.push(Message {
                role: Role::Assistant,
                parts: vec![Part::Text {
                    text: completion.text.clone(),
                }],
                tool_calls: completion.tool_calls.clone(),
                tool_call_id: None,
            });
            if !completion.text.is_empty() || !completion.tool_calls.is_empty() {
                let numbers = self.check_numbers(&completion.text);
                if !numbers.is_empty() {
                    sink(AssistantEvent::AnswerChecked {
                        numbers: numbers.clone(),
                    });
                }
                self.conversation.entries.push(Entry::Assistant {
                    text: completion.text.clone(),
                    numbers,
                });
                self.checkpoint();
            }
            self.conversation.updated = now();
            if completion.tool_calls.is_empty() {
                // An empty end (no text, no call) leaves the person with
                // nothing: the model is asked once to finish; a second empty
                // end is said to the person as it is.
                if completion.text.trim().is_empty() && !nudged {
                    nudged = true;
                    self.history.push(Message::user(
                        "Your last message was empty. Finish the task or say where it stands: what was done, what was measured on which data, what is missing, and whether the result is ready for use.",
                    ));
                    sink(AssistantEvent::Notice {
                        text: "The model ended without an answer; it was asked once to finish."
                            .into(),
                    });
                    continue;
                }
                return TurnEnd::Answered;
            }
            let mut waiting = None;
            for call in completion.tool_calls {
                if cancel.is_cancelled() {
                    // Every call gets an answer, so the history stays valid.
                    self.history.push(tool_message(
                        &call.id,
                        "not carried out: the person cancelled".into(),
                        vec![],
                    ));
                    continue;
                }
                if let Some(id) = &waiting {
                    self.history.push(tool_message(
                        &call.id,
                        format!("not carried out: waiting for the person's approval {id}"),
                        vec![],
                    ));
                    continue;
                }
                waiting = self.execute(call, cancel, sink);
            }
            if cancel.is_cancelled() {
                return self.fail("cancelled", "cancelled by the person".into(), sink);
            }
            if let Some(id) = waiting {
                return TurnEnd::WaitingForApproval { id };
            }
        }
        sink(AssistantEvent::Notice {
            text: format!(
                "The turn used its {} model requests; ask to go on.",
                self.settings.max_steps
            ),
        });
        TurnEnd::StepLimit
    }

    /// Cost from the listed prices when the provider reports none.
    fn priced(&self, mut usage: Usage) -> Usage {
        if usage.cost.is_none()
            && let (Some(i), Some(o), Some(input), Some(output)) = (
                self.model.prices.input,
                self.model.prices.output,
                usage.input_tokens,
                usage.output_tokens,
            )
        {
            usage.cost = Some(input as f64 * i + output as f64 * o);
            usage.cost_source = Some("estimated".into());
        } else if usage.cost.is_some() && usage.cost_source.is_none() {
            usage.cost_source = Some("reported".into());
        }
        usage
    }

    /// One model request, with bounded retries for failures where the same
    /// request may be sent again: only before any of the answer arrived. An
    /// answer broken off after it began ends the turn (spec section 12):
    /// sent again, its beginning would be shown twice, and the person
    /// decides whether to ask again.
    fn send(
        &self,
        request: &Request,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(AssistantEvent),
    ) -> Result<crate::provider::Completion, ProviderError> {
        let mut attempt = 0;
        loop {
            let mut began = false;
            let mut forward = |event: StreamEvent| {
                if let StreamEvent::TextDelta { text } = event {
                    began = true;
                    sink(AssistantEvent::TextDelta { text });
                }
            };
            match self.provider.complete(request, cancel, &mut forward) {
                Ok(c) => return Ok(c),
                Err(e) if e.kind.retryable() && began => {
                    return Err(ProviderError {
                        message: format!(
                            "the answer broke off after it began ({}); ask again to continue",
                            e.message
                        ),
                        ..e
                    });
                }
                Err(e) if e.kind.retryable() && attempt < self.settings.retries => {
                    attempt += 1;
                    // A limit per minute needs longer than a passing fault,
                    // when the service does not say how long.
                    let fallback = if e.kind == ErrorKind::RateLimited {
                        15 * u64::from(attempt)
                    } else {
                        1 << attempt
                    };
                    let wait = e.retry_after.unwrap_or(fallback).min(60);
                    sink(AssistantEvent::Notice {
                        text: format!("{}; trying again in {wait} s", e.kind.code()),
                    });
                    let until = Instant::now() + std::time::Duration::from_secs(wait);
                    while Instant::now() < until {
                        if cancel.is_cancelled() {
                            return Err(ProviderError::new(ErrorKind::Cancelled, "cancelled"));
                        }
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Carries out one call and answers it in the history. Returns the id of
    /// an approval it waits for.
    fn execute(
        &mut self,
        call: ToolCall,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(AssistantEvent),
    ) -> Option<String> {
        self.calls.insert(call.id.clone(), call.name.clone());
        sink(AssistantEvent::ToolStarted {
            id: call.id.clone(),
            tool: call.name.clone(),
            arguments: call.arguments.clone(),
        });
        // What the grant permits, listed yet or not: a call of a tool of a
        // group not listed lists that group (and the window is told).
        let spec = self
            .service
            .permitted_tools()
            .into_iter()
            .find(|s| s.name == call.name);
        let read_only = spec.as_ref().is_some_and(|s| s.read_only) && call.name != PROPOSE
            || call.name == POINT;
        let mut waiting = None;
        let outcome: Result<(Value, Vec<String>), ToolError> = (|| {
            if !call.arguments.is_object() {
                return Err(ToolError::new(
                    "malformed-tool-call",
                    "the arguments are not a JSON object; send them again as one",
                ));
            }
            if !read_only && self.executed.contains(&call.id) {
                return Err(ToolError::new(
                    "duplicate-call",
                    format!(
                        "call `{}` was already carried out; it is not repeated",
                        call.id
                    ),
                ));
            }
            let in_mode = call.name == PROPOSE && self.mode.proposes()
                || call.name == POINT
                || spec.is_some();
            if !in_mode {
                return Err(ToolError::new(
                    "not-in-mode",
                    format!(
                        "`{}` is not available in the mode {}; in it you may {}",
                        call.name,
                        self.mode.name(),
                        self.mode.allows()
                    ),
                ));
            }
            if !self.limits.allows_tool_call(&self.spent) {
                return Err(ToolError::new(
                    "budget",
                    "the tool calls of the budget are used",
                ));
            }
            // The workflow the person has open changes only by what they
            // accept, and is saved by them: whatever the mode permits, a
            // tool that would change or write it is refused here.
            if let Some(s) = &spec
                && !s.read_only
                && (matches!(s.permission, Permission::Edit | Permission::Write)
                    || call.name == "close_workflow")
                && call
                    .arguments
                    .get("document")
                    .and_then(Value::as_str)
                    .is_some_and(|d| self.service.is_adopted(d))
            {
                return Err(ToolError::new(
                    "propose-instead",
                    format!(
                        "`{}` would change the workflow the person has open: propose the change with `propose_change` instead; the person tries, accepts or rejects it, and saves it",
                        call.name
                    ),
                ));
            }
            if call.name == PROPOSE {
                return self.propose(&call.arguments, sink).map(|v| (v, vec![]));
            }
            if call.name == POINT {
                return self.point_out(&call.arguments, sink).map(|v| (v, vec![]));
            }
            let needs_approval = spec
                .as_ref()
                .is_some_and(|s| s.permission == Permission::Train || s.destructive);
            if needs_approval
                && !self
                    .approvals
                    .take(&call.name, &call.arguments, None, now())
            {
                let request = self.approvals.request(
                    &call.name,
                    &call.arguments,
                    None,
                    now(),
                    APPROVAL_LIFETIME,
                    format!("`{}` needs your approval before it runs", call.name),
                );
                sink(AssistantEvent::ApprovalRequested {
                    request: request.clone(),
                });
                self.conversation.entries.push(Entry::Approval {
                    id: request.id.clone(),
                    tool: call.name.clone(),
                    status: "requested".into(),
                });
                self.checkpoint();
                waiting = Some(request.id.clone());
                return Err(ToolError::new(
                    "approval-required",
                    format!(
                        "waiting for the person's approval {}; after it, make the same call again with the same arguments",
                        request.id
                    ),
                ));
            }
            self.spent.tool_calls += 1;
            let token = self.deadline(cancel);
            let out = self
                .service
                .call(&call.name, call.arguments.clone(), Some(token.clone()));
            // Ends the watch of the deadline; the call is over.
            token.cancel();
            let out = match out {
                Ok(out) => out,
                Err(e)
                    if self
                        .limits
                        .seconds
                        .is_some_and(|s| self.started.elapsed().as_secs() >= s) =>
                {
                    return Err(ToolError::new(
                        "budget",
                        format!(
                            "stopped: the {} seconds the person allowed are used ({})",
                            self.limits.seconds.unwrap_or(0),
                            e.message
                        ),
                    ));
                }
                Err(e) => return Err(e),
            };
            let images = out.images.into_iter().map(|i| i.base64).collect();
            Ok((out.json, images))
        })();
        let (ok, text, images, evidence, revision) = match outcome {
            Ok((json, images)) => {
                if !read_only {
                    self.executed.insert(call.id.clone());
                }
                let revision = json
                    .pointer("/outcome/revision")
                    .or_else(|| json.pointer("/revision"))
                    .and_then(Value::as_u64);
                let text = serde_json::to_string(&json).unwrap_or_default();
                (
                    true,
                    text,
                    images,
                    Evidence::of(&call.name, read_only),
                    revision,
                )
            }
            Err(e) => {
                let text = serde_json::to_string(&json!({
                    "error": {"code": e.code, "message": e.message, "details": e.details}
                }))
                .unwrap_or_default();
                (false, text, vec![], Evidence::Failed, None)
            }
        };
        let summary = summarize(&call.name, ok, &text);
        if self.service.take_listing_changed() {
            sink(AssistantEvent::Notice {
                text: format!(
                    "The model asked for more tools: listed now are {}. The next request is longer.",
                    self.service.listed_groups().join(", ")
                ),
            });
        }
        sink(AssistantEvent::ToolFinished {
            id: call.id.clone(),
            tool: call.name.clone(),
            ok,
            evidence,
            summary: summary.clone(),
            revision,
        });
        self.conversation.entries.push(Entry::Tool {
            id: call.id.clone(),
            tool: call.name.clone(),
            arguments: call.arguments.clone(),
            ok,
            evidence,
            summary,
            result: bounded(&text, RESULT_LIMIT),
            images: images.len(),
            revision,
        });
        self.checkpoint();
        let pixels = if self.model.capabilities.image_input == Some(true) {
            images
        } else {
            vec![]
        };
        let model_text = format!(
            "<tool_result kind=\"data\">{}</tool_result>",
            bounded(&text, MODEL_RESULT_LIMIT)
        );
        let mut message = tool_message(&call.id, model_text, vec![]);
        for (k, data) in pixels.into_iter().enumerate() {
            message.parts.push(Part::Image {
                media_type: "image/png".into(),
                data_base64: data,
                reference: format!("image {k} of call {}", call.id),
            });
        }
        self.history.push(message);
        waiting
    }

    /// A token for a tool call that is cancelled with the turn, or when the
    /// time the person allowed the conversation runs out: a long operation
    /// (a training that waits) ends then, instead of after it.
    fn deadline(&self, cancel: &CancellationToken) -> CancellationToken {
        // The call's own token: it follows the turn's, and the deadline;
        // cancelling it when the call is over leaves the turn alone.
        let until = self.limits.seconds.map(|limit| {
            Instant::now()
                + std::time::Duration::from_secs(limit).saturating_sub(self.started.elapsed())
        });
        let token = CancellationToken::new();
        let (outer, inner) = (cancel.clone(), token.clone());
        std::thread::spawn(move || {
            while !inner.is_cancelled() {
                if outer.is_cancelled() || until.is_some_and(|u| Instant::now() >= u) {
                    inner.cancel();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
        token
    }

    /// The numbers of an answer against the tool results the model received
    /// in this conversation.
    fn check_numbers(&self, answer: &str) -> Vec<crate::claims::NumberCheck> {
        let evidence: BTreeMap<&str, Evidence> = self
            .conversation
            .entries
            .iter()
            .filter_map(|e| match e {
                Entry::Tool {
                    id,
                    evidence,
                    ok: true,
                    ..
                } => Some((id.as_str(), *evidence)),
                _ => None,
            })
            .collect();
        let texts: Vec<(String, String, Evidence, String)> = self
            .history
            .iter()
            .filter(|m| m.role == Role::Tool)
            .filter_map(|m| {
                let id = m.tool_call_id.clone()?;
                let evidence = *evidence.get(id.as_str())?;
                let tool = self.calls.get(&id).cloned().unwrap_or_default();
                Some((id, tool, evidence, m.text()))
            })
            .collect();
        let results: Vec<crate::claims::Result<'_>> = texts
            .iter()
            .map(|(call, tool, evidence, text)| crate::claims::Result {
                call,
                tool,
                evidence: *evidence,
                text,
            })
            .collect();
        crate::claims::check_numbers(answer, &results)
    }

    /// Shows regions on an image the assistant looked at: only by the
    /// reference `get_image` gave, so a region is never shown on an image
    /// that was not seen; inside the image; changes nothing.
    fn point_out(
        &mut self,
        arguments: &Value,
        sink: &mut dyn FnMut(AssistantEvent),
    ) -> Result<Value, ToolError> {
        let reference = arguments["reference"].as_str().ok_or_else(|| {
            ToolError::invalid_arguments("`reference` (`i1`, … from `get_image`) is required")
        })?;
        let image = self.service.image_reference(reference).ok_or_else(|| {
            ToolError::new(
                "unknown-image-reference",
                format!("no image is kept as `{reference}`: look at it with `get_image` first"),
            )
        })?;
        let shapes: Vec<PointedShape> = serde_json::from_value(arguments["shapes"].clone())
            .map_err(|e| ToolError::invalid_arguments(format!("`shapes`: {e}")))?;
        if shapes.is_empty() || shapes.len() > 20 {
            return Err(ToolError::invalid_arguments("give 1 to 20 shapes"));
        }
        let (w, h) = (f64::from(image.width), f64::from(image.height));
        for (i, s) in shapes.iter().enumerate() {
            let inside = |x: f64, y: f64| {
                x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 && x <= w && y <= h
            };
            let ok = match s.kind.as_str() {
                "point" => inside(s.x, s.y),
                "rectangle" => {
                    s.width > 0.0
                        && s.height > 0.0
                        && inside(s.x, s.y)
                        && inside(s.x + s.width, s.y + s.height)
                }
                _ => false,
            };
            if !ok {
                return Err(ToolError::invalid_arguments(format!(
                    "shape {i}: a `rectangle` (x, y, width, height) or a `point` (x, y) inside the {}×{} image, in its source pixels",
                    image.width, image.height
                )));
            }
        }
        let note = arguments["note"].as_str().unwrap_or("").to_owned();
        sink(AssistantEvent::PointedOut {
            reference: reference.to_owned(),
            document: image.document.clone(),
            image: image.handle,
            frame: image.frame.clone(),
            shapes: shapes.clone(),
            note: note.clone(),
        });
        self.conversation.entries.push(Entry::PointedOut {
            reference: reference.to_owned(),
            shapes: shapes.clone(),
            note,
            document: image.document,
            image: Some(image.handle),
        });
        Ok(
            json!({"shown": shapes.len(), "image": reference, "note": "Shown to the person over the image; nothing changed. To put a region into the workflow, propose it with `propose_change`."}),
        )
    }

    /// Checks a proposed change on a copy and keeps it for the person.
    fn propose(
        &mut self,
        arguments: &Value,
        sink: &mut dyn FnMut(AssistantEvent),
    ) -> Result<Value, ToolError> {
        let document = arguments["document"]
            .as_str()
            .ok_or_else(|| ToolError::invalid_arguments("`document` is required"))?;
        let operations = arguments["operations"]
            .as_array()
            .ok_or_else(|| ToolError::invalid_arguments("`operations` is required"))?
            .clone();
        let revision = arguments["expected_revision"]
            .as_u64()
            .ok_or_else(|| ToolError::invalid_arguments("`expected_revision` is required"))?;
        let summary = arguments["summary"].as_str().unwrap_or("").to_owned();
        // A dry run changes nothing, but `edit_workflow` is an editing tool:
        // the grant allows it for this check only.
        let (profile, training) = self.mode.grant();
        self.service
            .set_grant(Permission::Edit.max(profile), training);
        let check = self.service.call(
            "edit_workflow",
            json!({"document": document, "expected_revision": revision,
                   "operations": operations, "dry_run": true}),
            None,
        );
        self.service.set_grant(profile, training);
        let check = check?;
        let before = check
            .json
            .pointer("/outcome/revision_before")
            .and_then(Value::as_u64)
            .unwrap_or(revision);
        if before != revision {
            return Err(ToolError::new(
                "stale-revision",
                format!("the document is at revision {before}, not {revision}: read it again"),
            ));
        }
        self.next_proposal += 1;
        let changes = self
            .service
            .patch_changes(document, &operations, revision)
            .unwrap_or(Value::Null);
        let proposal = Proposal {
            id: format!("p{}", self.next_proposal),
            document: document.to_owned(),
            base_revision: revision,
            summary,
            operations,
            check: check.json.clone(),
            changes,
            status: ProposalStatus::Proposed,
            trial: None,
            applied_revision: None,
        };
        self.proposals.insert(proposal.id.clone(), proposal.clone());
        self.conversation.entries.push(Entry::Proposal {
            id: proposal.id.clone(),
            status: "proposed".into(),
        });
        sink(AssistantEvent::ProposalMade {
            proposal: proposal.clone(),
        });
        Ok(json!({
            "proposal": proposal.id,
            "state": "proposed: nothing changes until the person accepts it",
            "executable": proposal.executable(),
            "changes": check.json.pointer("/outcome/changes"),
            "diagnostics": check.json.pointer("/outcome/diagnostics"),
        }))
    }

    /// The person accepts a proposal, from the window: applied as one
    /// transaction at its base revision. A document changed since is
    /// refused and left as it is.
    /// Runs the workflow with a proposal in it on a copy, for the person to
    /// see what it would give before deciding. A person's act like
    /// accepting: the mode does not limit it, and it changes nothing.
    pub fn try_proposal(&mut self, id: &str) -> Result<Proposal, ToolError> {
        let proposal = self
            .proposals
            .get(id)
            .ok_or_else(|| ToolError::new("not-found", format!("no proposal `{id}`")))?;
        if proposal.status != ProposalStatus::Proposed {
            return Err(ToolError::new(
                "decided",
                format!("proposal `{id}` is already {:?}", proposal.status).to_lowercase(),
            ));
        }
        let trial = self.service.preview_patch(
            &proposal.document,
            &proposal.operations,
            proposal.base_revision,
        )?;
        let proposal = self
            .proposals
            .get_mut(id)
            .ok_or_else(|| ToolError::new("not-found", format!("no proposal `{id}`")))?;
        proposal.trial = Some(trial);
        Ok(proposal.clone())
    }

    pub fn accept_proposal(&mut self, id: &str) -> Result<Proposal, ToolError> {
        let proposal = self
            .proposals
            .get(id)
            .cloned()
            .ok_or_else(|| ToolError::new("not-found", format!("no proposal `{id}`")))?;
        if proposal.status != ProposalStatus::Proposed {
            return Err(ToolError::new(
                "decided",
                format!("proposal `{id}` is already {:?}", proposal.status).to_lowercase(),
            ));
        }
        // Applying is the person's act: the grant of the mode does not
        // limit it, and the mode's grant is restored after.
        let (profile, training) = self.mode.grant();
        self.service
            .set_grant(Permission::Edit.max(profile), training);
        let applied = self.service.call(
            "edit_workflow",
            json!({"document": proposal.document, "expected_revision": proposal.base_revision,
                   "operations": proposal.operations,
                   "description": format!("Assistant proposal {id}: {}", proposal.summary)}),
            None,
        );
        self.service.set_grant(profile, training);
        let status = match &applied {
            Ok(out) => {
                let revision = out
                    .json
                    .pointer("/outcome/revision")
                    .and_then(Value::as_u64);
                if let Some(p) = self.proposals.get_mut(id) {
                    p.status = ProposalStatus::Accepted;
                    p.applied_revision = revision;
                }
                "accepted"
            }
            Err(e) if e.code == "stale-revision" => {
                if let Some(p) = self.proposals.get_mut(id) {
                    p.status = ProposalStatus::Stale;
                }
                "stale"
            }
            Err(_) => "failed",
        };
        self.conversation.entries.push(Entry::Proposal {
            id: id.to_owned(),
            status: status.into(),
        });
        let note = match &applied {
            Ok(_) => format!("The person accepted proposal {id}; it is applied."),
            Err(e) => format!("Proposal {id} could not be applied: {}", e.message),
        };
        self.history.push(Message::user(note));
        applied?;
        self.proposals
            .get(id)
            .cloned()
            .ok_or_else(|| ToolError::new("not-found", "proposal"))
    }

    /// The person rejects a proposal: nothing changes.
    pub fn reject_proposal(&mut self, id: &str) -> Result<(), ToolError> {
        let p = self
            .proposals
            .get_mut(id)
            .ok_or_else(|| ToolError::new("not-found", format!("no proposal `{id}`")))?;
        if p.status != ProposalStatus::Proposed {
            return Err(ToolError::new("decided", "the proposal is already decided"));
        }
        p.status = ProposalStatus::Rejected;
        self.conversation.entries.push(Entry::Proposal {
            id: id.to_owned(),
            status: "rejected".into(),
        });
        self.history
            .push(Message::user(format!("The person rejected proposal {id}.")));
        Ok(())
    }
}

fn tool_message(id: &str, text: String, images: Vec<Part>) -> Message {
    let mut parts = vec![Part::Text { text }];
    parts.extend(images);
    Message {
        role: Role::Tool,
        parts,
        tool_calls: vec![],
        tool_call_id: Some(id.to_owned()),
    }
}

/// One line for the person: the tool and the result's gist.
fn summarize(tool: &str, ok: bool, text: &str) -> String {
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    if !ok {
        let message = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("failed");
        return format!("{tool}: {}", bounded(message, 160));
    }
    let gist = ["summary", "message", "status", "note"]
        .iter()
        .find_map(|k| value.get(*k).and_then(Value::as_str))
        .map(|s| bounded(s, 120));
    match gist {
        Some(g) => format!("{tool}: {g}"),
        None => format!("{tool}: done"),
    }
}

#[cfg(test)]
mod deadline_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_tool_call_is_cancelled_when_the_time_allowed_runs_out() {
        let root = std::env::temp_dir().join(format!("ov-deadline-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let config = ov_agent::Config::new(std::slice::from_ref(&root), Permission::Read).unwrap();
        let service = AgentService::new(ov_agent::registry().unwrap(), config);
        let provider = Arc::new(crate::mock::MockProvider::new(
            "http://127.0.0.1:9/v1",
            vec![],
        ));
        let model = provider.model.clone();
        let mut a = Assistant::new(service, provider, model, Mode::Experiment, "d");
        let turn = CancellationToken::new();
        // No limit: not cancelled by time, and cancelling it leaves the turn alone.
        let own = a.deadline(&turn);
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!own.is_cancelled());
        own.cancel();
        assert!(!turn.is_cancelled());
        a.limits.seconds = Some(0);
        let token = a.deadline(&turn);
        let began = Instant::now();
        while !token.is_cancelled() && began.elapsed() < std::time::Duration::from_secs(2) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(token.is_cancelled(), "not cancelled at the deadline");
        // Cancelling the turn cancels the call too.
        a.limits.seconds = Some(3600);
        let token = a.deadline(&turn);
        turn.cancel();
        let began = Instant::now();
        while !token.is_cancelled() && began.elapsed() < std::time::Duration::from_secs(2) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(token.is_cancelled());
    }
}
