//! The engineering assistant of the window (ADR 0089, spec section 8): the
//! commands only pass requests on to `ov_assistant::Host`, which acts on
//! the documents the person has open through the shared tool layer. The
//! provider is the one the person configured (`assistant.json` in the
//! application's data folder, the key in the platform's credential store);
//! in a debug build started for the end-to-end scenarios
//! `OV_ASSISTANT_SCRIPT` names a scripted fixture instead.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ov_agent::{AgentService, Config, Permission, ToolError};
use ov_assistant::context::ContextCard;
use ov_assistant::conversation::{Conversation, ConversationStore, Listed};
use ov_assistant::credentials::{CredentialStore, PlatformStore, Secret};
use ov_assistant::host::waits_for_person;
use ov_assistant::host::{ProviderKind, ProviderSettings, ProviderView};
use ov_assistant::mock::MockProvider;
use ov_assistant::transfer::{TransferClass, TransferKind};
use ov_assistant::{
    Activity, Assistant, AssistantEvent, Host, HostState, Mode, ModelInfo, ModelProvider, Progress,
    Proposal, TurnEnd,
};
use ov_core::{CancellationToken, Registry};
use ov_session::ErrorView;
use ov_tasks::{Priority, TaskSpec, Tasks};
use tauri::{AppHandle, Manager, State};

use crate::documents::AppState;
use crate::tasks::WindowTasks;
use crate::{CommandResult, lock};

/// The credential store's service name.
const SERVICE: &str = "openvision";
/// The money limit of a conversation with a remote model when the person
/// set none: requests whose price is unknown are then refused (budget.rs).
const REMOTE_USD: f64 = 1.0;

pub struct AssistantState {
    registry: Arc<Registry>,
    host: Mutex<Option<Arc<Host>>>,
}

impl AssistantState {
    pub fn new(registry: Arc<Registry>) -> Self {
        Self {
            registry,
            host: Mutex::new(None),
        }
    }

    fn host(&self) -> CommandResult<Arc<Host>> {
        lock(&self.host).clone().ok_or_else(|| ErrorView {
            kind: "assistant-closed".into(),
            message: "no conversation is open".into(),
            diagnostics: Vec::new(),
        })
    }

    /// Ends the turn in progress, for a window that closes.
    pub fn stop(&self) {
        if let Some(h) = lock(&self.host).as_ref() {
            h.cancel();
        }
    }
}

fn view(e: ToolError) -> ErrorView {
    ErrorView {
        kind: e.code,
        message: e.message,
        diagnostics: Vec::new(),
    }
}

fn failed(kind: &str, message: impl Into<String>) -> ErrorView {
    ErrorView {
        kind: kind.into(),
        message: message.into(),
        diagnostics: Vec::new(),
    }
}

fn settings_file(app: &AppHandle) -> CommandResult<PathBuf> {
    let base = app.path().app_local_data_dir();
    Ok(base
        .map_err(|e| failed("io", e.to_string()))?
        .join("assistant.json"))
}

fn read_settings(app: &AppHandle) -> CommandResult<Option<ProviderSettings>> {
    let file = settings_file(app)?;
    match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| failed("invalid-settings", format!("{}: {e}", file.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(failed("io", e.to_string())),
    }
}

/// The scripted fixture, only for the end-to-end scenarios.
fn fixture() -> Option<PathBuf> {
    let testing = cfg!(debug_assertions) && std::env::var_os("OV_E2E_DEVTOOLS_PORT").is_some();
    testing
        .then(|| std::env::var_os("OV_ASSISTANT_SCRIPT").map(PathBuf::from))
        .flatten()
}

fn key_of(settings: &ProviderSettings) -> Option<Secret> {
    PlatformStore::new(SERVICE).get(&settings.endpoint).ok()
}

/// The adapter of the protocol the person chose. What it discovers is
/// kept as discovered; what the person declared is added only when a
/// conversation starts (`ProviderSettings::effective_model`).
fn provider(settings: &ProviderSettings) -> CommandResult<Arc<dyn ModelProvider>> {
    let refused = |e: ov_assistant::ProviderError| failed(e.kind.code(), e.message);
    let key = key_of(settings);
    Ok(match settings.kind {
        ProviderKind::OpenaiCompatible => {
            let mut options = ov_provider_openai::Options::new(&settings.endpoint);
            options.cache_breakpoints = settings.cache_breakpoints;
            options.extra_body = settings
                .extra_body
                .as_ref()
                .and_then(|v| v.as_object().cloned());
            Arc::new(ov_provider_openai::OpenAiCompatible::new(options, key).map_err(refused)?)
        }
        ProviderKind::Anthropic => {
            let mut options = ov_provider_anthropic::Options::new(&settings.endpoint);
            options.cache_breakpoints = settings.cache_breakpoints;
            Arc::new(ov_provider_anthropic::Anthropic::new(options, key).map_err(refused)?)
        }
        ProviderKind::Gemini => Arc::new(
            ov_provider_gemini::Gemini::new(
                ov_provider_gemini::Options::new(&settings.endpoint),
                key,
            )
            .map_err(refused)?,
        ),
    })
}

#[tauri::command(async)]
pub fn assistant_settings(app: AppHandle) -> CommandResult<ProviderView> {
    let settings = read_settings(&app)?;
    Ok(ProviderView {
        has_key: settings.as_ref().and_then(key_of).is_some(),
        transfer: settings.as_ref().map(|s| TransferClass::of(&s.endpoint)),
        settings,
        fixture: fixture().is_some(),
    })
}

/// Keeps the provider settings; a key given is put in the credential store
/// and never written anywhere else or returned.
#[tauri::command(async)]
pub fn assistant_configure(
    app: AppHandle,
    settings: ProviderSettings,
    key: Option<String>,
    forget_key: bool,
) -> CommandResult<ProviderView> {
    let store = PlatformStore::new(SERVICE);
    if forget_key {
        store
            .delete(&settings.endpoint)
            .map_err(|e| failed("credential-store", e.to_string()))?;
    }
    if let Some(key) = key.filter(|k| !k.trim().is_empty()) {
        store
            .set(&settings.endpoint, &Secret::new(key.trim()))
            .map_err(|e| failed("credential-store", e.to_string()))?;
    }
    let file = settings_file(&app)?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| failed("io", e.to_string()))?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| failed("io", e.to_string()))?;
    std::fs::write(&file, text).map_err(|e| failed("io", e.to_string()))?;
    assistant_settings(app)
}

/// The models the configured endpoint describes. Sends no project data.
#[tauri::command(async)]
pub fn assistant_models(app: AppHandle) -> CommandResult<Vec<ModelInfo>> {
    if fixture().is_some() {
        return Ok(vec![
            MockProvider::new("http://127.0.0.1/fixture", vec![]).model,
        ]);
    }
    let settings = read_settings(&app)?
        .ok_or_else(|| failed("assistant-unconfigured", "no provider is configured"))?;
    let models = provider(&settings)?
        .models(&CancellationToken::new())
        .map_err(|e| failed(e.kind.code(), e.message))?;
    Ok(models)
}

/// Opens a conversation (a new one, or `conversation` again) in the project
/// folder `root`; the assistant's tools reach no file outside it.
#[tauri::command(async)]
pub fn assistant_start(
    app: AppHandle,
    state: State<'_, AssistantState>,
    tasks: State<'_, WindowTasks>,
    root: String,
    mode: Mode,
    conversation: Option<String>,
) -> CommandResult<HostState> {
    let root = PathBuf::from(&root);
    if !root.is_dir() {
        return Err(failed(
            "not-a-folder",
            format!("`{}` is not a folder", root.display()),
        ));
    }
    if let Some(old) = lock(&state.host).take() {
        old.cancel();
    }
    let (provider, model, settings) = match fixture() {
        Some(script) => {
            let text = std::fs::read_to_string(&script).map_err(|e| failed("io", e.to_string()))?;
            let steps = ov_assistant::mock::script(&text)
                .map_err(|e| failed("invalid-script", e.to_string()))?;
            let mock = MockProvider::new("http://127.0.0.1/fixture", steps);
            let model = mock.model.clone();
            (Arc::new(mock) as Arc<dyn ModelProvider>, model, None)
        }
        None => {
            let settings = read_settings(&app)?
                .ok_or_else(|| failed("assistant-unconfigured", "no provider is configured"))?;
            let model = settings
                .effective_model()
                .ok_or_else(|| failed("assistant-unconfigured", "no model is chosen"))?;
            (provider(&settings)?, model, Some(settings))
        }
    };
    let config = Config::new(std::slice::from_ref(&root), Permission::Read)
        .map_err(|e| failed("not-a-folder", e))?;
    // The training workers the registry was made with, so that a training
    // the assistant starts can run where the catalog says it can.
    let service = AgentService::new(Arc::clone(&state.registry), config)
        .with_training(ov_train::service::Installed::find());
    let store = ConversationStore::of_project(&root);
    let mut assistant = match conversation {
        Some(id) => {
            let stored = store
                .load(&id)
                .map_err(|e| failed("conversation", e.to_string()))?;
            Assistant::resume(service, provider, model, stored)
        }
        None => {
            let id = format!("c{}", unique());
            Assistant::new(service, provider, model, mode, &id)
        }
    };
    if let Some(s) = settings {
        assistant.limits = s.limits.clone();
        let remote = TransferClass::of(&s.endpoint) == TransferClass::Remote;
        if remote && assistant.limits.usd.is_none() {
            assistant.limits.usd = Some(REMOTE_USD);
        }
        assistant.forbid_remote(s.remote_forbidden);
    }
    // The project's own choice adds to the application's; never loosens it.
    let policy = ov_assistant::policy::load(&root);
    if policy.remote_forbidden {
        assistant.forbid_remote(true);
    }
    let activity = Arc::new(TaskActivity::new(tasks.tasks()));
    let host = Arc::new(Host::new(assistant, &root).with_activity(activity));
    let shown = host.state().map_err(view)?;
    *lock(&state.host) = Some(host);
    Ok(shown)
}

/// What the project allows the assistant.
#[tauri::command(async)]
pub fn assistant_policy(root: String) -> ov_assistant::policy::ProjectPolicy {
    ov_assistant::policy::load(Path::new(&root))
}

/// The person's choice for the project: kept in its `.openvision`, where no
/// tool writes, and applied at once to a conversation open on it.
#[tauri::command(async)]
pub fn assistant_set_policy(
    state: State<'_, AssistantState>,
    root: String,
    remote_forbidden: bool,
) -> CommandResult<ov_assistant::policy::ProjectPolicy> {
    let root = PathBuf::from(root);
    ov_assistant::policy::save(&root, remote_forbidden)
        .map_err(|e| failed("policy-not-saved", e.to_string()))?;
    let policy = ov_assistant::policy::load(&root);
    if let Some(host) = lock(&state.host).clone()
        && host.root() == root
        && policy.remote_forbidden
    {
        host.forbid_remote().map_err(view)?;
    }
    Ok(policy)
}

/// What the Task Center is told about a piece of the assistant's work.
enum Say {
    Stage(String),
    Waiting(String),
    End(Option<(String, String)>),
}

/// One piece of the assistant's work, from a message until it is answered
/// (the waits for the person's decisions included), as one task of the
/// window: seen with what it does now, stopped from the Task Center.
struct TaskActivity {
    tasks: Tasks,
    open: Mutex<Option<Sender<Say>>>,
}

impl TaskActivity {
    fn new(tasks: Tasks) -> Self {
        Self {
            tasks,
            open: Mutex::new(None),
        }
    }

    fn say(&self, say: Say) {
        if let Some(open) = lock(&self.open).as_ref() {
            let _ = open.send(say);
        }
    }

    fn open(&self, title: String, cancel: &CancellationToken) -> Sender<Say> {
        let (tx, rx) = mpsc::channel::<Say>();
        let tasks = self.tasks.clone();
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            let by = ov_data::Author::person(&crate::data::data_author());
            let mut spec = TaskSpec::new("assistant.answer", title, by);
            spec.priority = Priority::Interactive;
            let stop = cancel.clone();
            let _ = tasks.run_with(spec, cancel, |running| {
                running.stage("Asking the model");
                loop {
                    match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(Say::Stage(s)) => running.stage(s),
                        Ok(Say::Waiting(w)) => running.waiting(w),
                        Ok(Say::End(None)) => return Ok(()),
                        Ok(Say::End(Some((code, message)))) => {
                            return ov_data::error(&code, &message);
                        }
                        // Stopped from the Task Center while it waits for the person.
                        Err(RecvTimeoutError::Timeout) if stop.is_cancelled() => {
                            return ov_data::error("cancelled", "it was stopped");
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return Ok(()),
                    }
                }
            });
        });
        tx
    }
}

impl Activity for TaskActivity {
    fn working(&self, title: Option<&str>, cancel: &CancellationToken) {
        let mut open = lock(&self.open);
        match title {
            Some(title) => {
                // A new message while one waited: the earlier work is left as it was.
                if let Some(old) = open.take() {
                    let _ = old.send(Say::End(None));
                }
                *open = Some(self.open(title.to_owned(), cancel));
            }
            None => match open.as_ref() {
                Some(tx) => {
                    let _ = tx.send(Say::Stage("Asking the model".into()));
                }
                None => *open = Some(self.open("Continuing the conversation".into(), cancel)),
            },
        }
    }

    fn event(&self, event: &AssistantEvent) {
        if let AssistantEvent::ToolStarted { tool, .. } = event {
            self.say(Say::Stage(tool.replace('_', " ")));
        }
    }

    fn ended(&self, end: &TurnEnd) {
        if waits_for_person(end) {
            let why = match end {
                TurnEnd::WaitingForApproval { .. } => "Waiting for your approval",
                _ => "Waiting for your consent to send",
            };
            self.say(Say::Waiting(why.into()));
            return;
        }
        let failure = match end {
            TurnEnd::Cancelled => Some(("cancelled".into(), "it was stopped".into())),
            TurnEnd::Failed { code, message } => Some((code.clone(), message.clone())),
            TurnEnd::StepLimit => Some((
                "step-limit".into(),
                "the steps of one answer were used".into(),
            )),
            _ => None,
        };
        if let Some(open) = lock(&self.open).take() {
            let _ = open.send(Say::End(failure));
        }
    }
}

fn unique() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{now:x}")
}

/// Makes the open document `document` known to the assistant's tools; the
/// answer is the name the tools use for it.
#[tauri::command(async)]
pub fn assistant_attach(
    state: State<'_, AssistantState>,
    documents: State<'_, AppState>,
    document: u32,
) -> CommandResult<String> {
    let doc = documents
        .get(document)
        .ok_or_else(|| failed("closed_document", "this document is no longer open"))?;
    state.host()?.adopt(doc.shared()).map_err(view)
}

#[tauri::command(async)]
pub fn assistant_send(
    state: State<'_, AssistantState>,
    text: String,
    card: ContextCard,
    images: Vec<ov_assistant::ImageAttachment>,
) -> CommandResult<()> {
    state.host()?.send(text, card, images).map_err(view)
}

/// Continues the turn after an approval or a consent.
#[tauri::command(async)]
pub fn assistant_proceed(state: State<'_, AssistantState>) -> CommandResult<()> {
    state.host()?.proceed().map_err(view)
}

#[tauri::command(async)]
pub fn assistant_progress(state: State<'_, AssistantState>, after: u32) -> CommandResult<Progress> {
    Ok(state.host()?.progress(after))
}

#[tauri::command(async)]
pub fn assistant_cancel(state: State<'_, AssistantState>) -> CommandResult<()> {
    state.host()?.cancel();
    Ok(())
}

#[tauri::command(async)]
pub fn assistant_state(state: State<'_, AssistantState>) -> CommandResult<HostState> {
    state.host()?.state().map_err(view)
}

/// Accepts a proposal: one change of the document, one undo step.
#[tauri::command(async)]
pub fn assistant_accept(
    state: State<'_, AssistantState>,
    proposal: String,
) -> CommandResult<Proposal> {
    state.host()?.accept(&proposal).map_err(view)
}

/// Runs the workflow with a proposal in it on a copy; the document stays.
#[tauri::command(async)]
pub fn assistant_try(
    state: State<'_, AssistantState>,
    proposal: String,
) -> CommandResult<Proposal> {
    state.host()?.try_proposal(&proposal).map_err(view)
}

#[tauri::command(async)]
pub fn assistant_reject(state: State<'_, AssistantState>, proposal: String) -> CommandResult<()> {
    state.host()?.reject(&proposal).map_err(view)
}

#[tauri::command(async)]
pub fn assistant_decide(
    state: State<'_, AssistantState>,
    request: String,
    grant: bool,
) -> CommandResult<()> {
    state.host()?.decide(&request, grant).map_err(view)
}

#[tauri::command(async)]
pub fn assistant_consent(
    state: State<'_, AssistantState>,
    kinds: Vec<TransferKind>,
) -> CommandResult<()> {
    state.host()?.consent(&kinds).map_err(view)
}

#[tauri::command(async)]
pub fn assistant_mode(state: State<'_, AssistantState>, mode: Mode) -> CommandResult<()> {
    state.host()?.set_mode(mode).map_err(view)
}

#[tauri::command(async)]
pub fn assistant_rename(state: State<'_, AssistantState>, title: String) -> CommandResult<()> {
    state.host()?.rename(&title).map_err(view)
}

fn store(root: &str) -> ConversationStore {
    ConversationStore::of_project(Path::new(root))
}

#[tauri::command(async)]
pub fn assistant_conversations(root: String) -> CommandResult<Vec<Listed>> {
    store(&root)
        .list()
        .map_err(|e| failed("conversation", e.to_string()))
}

#[tauri::command(async)]
pub fn assistant_conversation(root: String, id: String) -> CommandResult<Conversation> {
    store(&root)
        .load(&id)
        .map_err(|e| failed("conversation", e.to_string()))
}

#[tauri::command(async)]
pub fn assistant_delete_conversation(root: String, id: String) -> CommandResult<()> {
    store(&root)
        .delete(&id)
        .map_err(|e| failed("conversation", e.to_string()))
}

/// A kept conversation under another title.
#[tauri::command(async)]
pub fn assistant_rename_conversation(root: String, id: String, title: String) -> CommandResult<()> {
    store(&root)
        .rename(&id, &title)
        .map_err(|e| failed("conversation", e.to_string()))
}

/// Writes the conversation as Markdown to the file the person chose.
#[tauri::command(async)]
pub fn assistant_export_to(root: String, id: String, path: String) -> CommandResult<()> {
    let c = store(&root)
        .load(&id)
        .map_err(|e| failed("conversation", e.to_string()))?;
    std::fs::write(&path, c.export_markdown()).map_err(|e| failed("io", format!("{path}: {e}")))
}

/// The conversation as Markdown, for the person to keep or share.
#[tauri::command(async)]
pub fn assistant_export(root: String, id: String) -> CommandResult<String> {
    let c = store(&root)
        .load(&id)
        .map_err(|e| failed("conversation", e.to_string()))?;
    Ok(c.export_markdown())
}
