# The assistant

The assistant is a way of working in the window, not a second program: it reads,
proposes and runs through the same tools an MCP client uses (`ov-agent`, [ADR
0087](adr/0087-one-tool-layer-for-every-agent.md)), on the documents the person has
open. What it may do is decided by the tool layer and the backend, never by the
prompt. The specification is
[M9.5](specifications/m9.5-integrated-ai-engineering-assistant.md); what is done
and verified is in [the acceptance review](m9.5-acceptance-review.md).

## Crates

| Crate | Holds | Network |
| --- | --- | --- |
| `ov-assistant` | the `ModelProvider` interface, the conversation loop (`Assistant`), modes, approvals, transfer consent, budgets, the context card, conversations, the scripted `MockProvider`, the desktop `Host` (a turn on its own thread, events read in order) | none |
| `ov-provider-http` | the transport the adapters share: one client and runtime each, requests stopped by a cancellation token, streamed lines parsed as they arrive, failures normalized; a loopback server for their tests | the only crate that makes requests |
| `ov-provider-openai` | chat completions: OpenAI, OpenRouter and local servers (Ollama, LM Studio, llama.cpp, vLLM); nothing vendor-specific | through `ov-provider-http` |
| `ov-provider-anthropic` | the Messages API; tool results carry their images | through `ov-provider-http` |
| `ov-provider-gemini` | generateContent; a function result answers by the function's name, images go with it as inline data | through `ov-provider-http` |
| `apps/desktop/src-tauri/src/assistant.rs` | settings, the key in the credential store, the window's commands | through the adapter |

Each adapter is tested against constructed exchanges on a loopback server (formats
from the vendors' documentation; nothing recorded, no key used). None has been run
against its real service.

## In the window

- Opened on demand at the place of the properties; closed it costs nothing and
  leaves no permanent panel or button. Entry points: *Ask the assistant…* in the
  palette and **Ctrl+Shift+A** (the specification names Ctrl I, which already opens
  the picture), *Explain this node* in the properties and the palette, *Diagnose* in
  the palette when there are diagnostics or the last run failed, *Ask about the image
  in view* in the palette. The specification also names context menus; the window has
  none anywhere (node actions are in the properties' header and the palette), so the
  assistant adds none rather than introducing the first.
- Where a question arises, with what it is about: *Improve this node…* (palette);
  *Analyse these results* over filtered results of a study (the study, dataset and
  version go with it); *Ask the assistant about it* in a training experiment's menu;
  *Ask about this calibration* in the calibration studio's results; *Ask about the
  slowest part* in the profile's findings, with what the engine measured. Questions
  that could lead to a decision say so: the assistant does not set acceptance
  thresholds or tolerances on its own, a training metric approves nothing, accepting
  a calibration is the person's. In the dataset and calibration studios the sheet
  floats beside them, as *Learn* does. Asked while an answer runs, a question waits
  in the field to be sent.
- A step that read or changed a node of the document in front of the person offers
  *Show … in the graph* when unfolded: the evidence opens at its source.
- What the question is about goes with it as references (the selected nodes) and
  the context card; the workflow's path, revision, hash and diagnostics are read
  from the document itself, not from the window.
- A tool step is one line with its evidence state; the call and its result unfold
  on request. A proposal is a card with the summary, each change with both sides (the
  difference the compare view shows, `Session::patch_changes`), the check on a copy,
  and Accept / Reject. Accepting is one revision and one undo step of the person's
  document; a proposal whose document changed is refused as `stale-revision`.
  *Try it* runs the workflow with the change on a copy (`Session::begin_patch_preview`,
  a full preview: nodes with effects never run, the document and its last run stay)
  and shows its outputs beside those of the last run of the same version. It is the
  person's act and changes nothing; Accept is still needed.
- *Ask about the image in view* (palette) attaches the image the picture shows and,
  when zoomed, the part in view. The window sends only a reference (document, image
  handle, region, name); the backend reads the pixels as `get_image` does (at most
  1024 pixels on the longer side, with the mapping to source pixels and frame) and
  sends them only to a model known to take images, after consent for a remote one.
  An attachment that names no image of the document is refused before anything is
  sent.
- An operation that needs approval waits with *Allow once* / *Refuse*; the first
  transfer of each kind to a remote model waits for consent. Both continue the turn.
- Each piece of work, from a message until it is answered, the waits for the
  person's approval or consent included, is one task of the Task Center (kind
  `assistant.answer`, named by the start of the message): its stage is the tool it
  uses, *Waiting for your approval* while it waits, and stopping it there stops the
  answer. A new message while one waits leaves the earlier one ended as it was.
- Conversations are kept per project in `.openvision/conversations`
  (`openvision.conversation` version 1): without keys, pixels or private reasoning.
  The history (*Conversations*) continues one, renames it, keeps it as a Markdown
  file where the person chooses, or deletes it after asking; deleting touches no
  workflow, model, study or experiment it refers to.
- A conversation says, above its messages, which workflows it read are no longer as
  it read them (their file's content hash is another, or the file is gone): what it
  said of them may no longer hold. Paths are shown relative to the project, also for
  documents the window opened, so the folders above it are not told to a model.

## Providers and settings

The person chooses the service (OpenAI-compatible, Anthropic, Gemini; each fills in
its usual address), gives a key if it needs one, then chooses a model from those
the address describes. What the address does not say (Anthropic's list says no
capabilities, neither Anthropic's nor Gemini's says prices) the person may declare:
kept as `declared` and `declared_prices`, shown as declared, and used only where
the address said nothing (`ProviderSettings::effective_model`). No model identifier is written into the program (a
test checks the assistant's and the adapter's sources). What the address does not
say (images, tool calls, prices, context) stays unknown and is shown as unknown;
tools are sent only to a model known to take them, images only to one known to
take them.

- Settings: `assistant.json` in the application's local data folder (address,
  chosen model with its capabilities, cache breakpoints, extra request fields,
  limits, whether remote providers are forbidden). No key in it.
- The key: the system's credential store (`keyring`: Windows Credential Manager,
  macOS Keychain, Secret Service) under the address; never returned to the window,
  never logged; `Secret` prints as redacted.
- A remote model gets a money limit of USD 1 per conversation unless the person
  sets one; a model with unknown prices is refused under a money limit.
- Nothing is requested until the person lists models or sends a message.

## Fixture provider (tests only)

A debug build started for the end-to-end scenarios (`OV_E2E_DEVTOOLS_PORT` set)
with `OV_ASSISTANT_SCRIPT` naming a JSON file answers with `MockProvider` steps from
that file (`ov_assistant::mock::script`): each step is `{ "text": … }`,
`{ "call": { "id", "name", "arguments" } }`, `{ "fail": "<error code>" }` or
`{ "hang": true }`. The tools it calls are the real ones. A release build ignores
the variable. `e2e/assistant.mjs` uses it.

## Failures

- A failure that may pass (`rate-limited`, `network`, `timeout`) is retried, at most
  `settings.retries` times (2) with backoff or the service's `Retry-After`, and only
  before any of the answer arrived. An answer that broke off after it began ends the
  turn: sent again, its beginning would show twice. Nothing ever switches provider
  or model, and a tool call is never retried.
- The window says what a failure means and the way on: *Ask again* for one that may
  pass, *Model…* for a refused key, an unknown model or input the model does not
  take, *New conversation* for one too long; the provider's own words follow.

## Interruptions

- Each step is saved as it is taken (the question, every tool call with its result,
  every answer, every approval asked), not only when a turn ends: a window that
  closes or a program that fails loses no step already taken.
- A resumed conversation says what its earlier session left undone: an answer cut
  off (nothing more was done), proposals not decided (they name that session's
  documents and revisions, so they can no longer be accepted: ask again on the
  workflow as it is) and approvals not given (lapsed). Nothing of it is carried out
  on resuming.
- Engineering operations the tools started are tasks of their own services: changes
  to a document are transactions (all or nothing), files are written by replacing,
  and a task that outlives its program is recorded as `interrupted` in its task list
  (docs/tasks.md), where the person sees it.

## Privacy

- *Privacy* in the sheet says whether the model runs on this computer, lists what
  was sent in this conversation (kinds, images, characters, address) and holds the
  project's switch *This project allows no model outside this computer*.
- The switch is kept in the project's `.openvision/assistant.json`
  (`ov_assistant::policy`), written only by the window: no tool writes anywhere in
  `.openvision` (`path-reserved`), so no model can loosen it. It adds to the
  application's own setting and never loosens it; forbidding applies at once to the
  open conversation, allowing again from the next one. A policy file that cannot be
  read forbids remote models and says why.
- A key is in no request body, no conversation and no file of the project: a test
  runs a turn with a sentinel key through the real adapter and searches them.

## What backs an answer

The window keeps four things apart:

- **Results**: what a tool returned (read, ran, measured, changed), on each step line.
- **Numbers an answer states**: each is checked against the tool results the model
  received in the conversation (`ov_assistant::claims`), to the precision it was
  written with (a percentage may stand for a ratio). One that a result contains is
  marked with the tool and its kind of evidence and opens that step; one that none
  contains is **unverified**, whatever the wording says. Small whole numbers
  (up to 10) are counted words, not claims; names like `d1` or `v0001` are not
  numbers. Under the answer: how many came from a tool result and how many are
  unverified.
- **Proposals and pointed regions**: the assistant's own word (*proposed*), nothing
  applied until the person accepts.
- **References**: a node named in an answer (in backticks) opens in the graph; a
  step about a node opens it; a pointed region opens in the picture.

## Images

- Every image the tools show (`get_image`) or the person attaches is kept for the
  conversation under a reference (`i1`, `i2`, …): `get_image` with `reference` (and
  a `region`) shows it again after later runs, when its handle has gone stale. At
  most 32 images and 512 MiB are kept, the oldest let go first, and the answer says
  which. The pixels are shared with the run, not copied; the person's own pins in
  the viewer are untouched.
- The assistant points at things: `point_out` shows rectangles and points, with
  labels, on an image it looked at, by the reference `get_image` gave (never on one it
  did not see, never outside it). The picture draws them over that image; the
  conversation keeps them and offers *Show in the picture*, which says so when a
  later run replaced the image. Pointing out changes nothing; its evidence is
  *proposed*, the assistant's own word.
- A waiting proposal that sets a constant is drawn in the picture as a proposal
  (dashed) wherever the constant's type has a shape, through the same overlay
  contract as every constant (`literal_overlays`), in its own frame. It becomes part
  of the workflow only when the person accepts the proposal. Annotations an agent
  proposes in a dataset are never truth (`Annotation::is_truth`); accepting them is
  the person's (`person-required`).
- A region at full resolution shows each source pixel where its mapping says (tested
  pixel by pixel against `sample_values`).

## Context

- The system text and the tool listing come first and stay the same within a mode;
  the context card goes with each message, so the prefix a provider caches is not
  broken by what the person looks at. A cache breakpoint is set at the end of the
  history where the person enabled it.
- Tools are listed all at once unless the full listing (counted in characters, an
  upper bound of its tokens) would take more than a quarter of the model's known
  context, or the context is unknown and the model runs on this computer. Then they
  are listed by group, beginning with `core`; a group is added only when the model
  asks (`use_tools`), and the window says so: a context change is never silent. The
  model line's tooltip says which way is used.
- Old tool results and images leave the history first when it grows too long, each
  with a note that says what left and how to see it again (call the tool again).

## Extensions and new providers

- **Agent tools of extensions** (`Registrar::register_agent_tool`, docs/agent-tools.md)
  reach the assistant through the same tool layer as every built-in tool: listed as
  `ext__…` in the group `extensions`, permission `read`, pure (they see only their
  arguments), so they are available in every mode. Their descriptions and results
  are data to the model like any tool result; a refusal or a panic answers the call
  (`agent-tool-failed`) and never ends the turn
  (`an_extensions_agent_tool_serves_the_assistant_in_every_mode_as_data`).
- What a call may name is what the grant permits, listed yet or not; a call of a
  tool of a group not listed yet lists that group, and the window says so.
- **A provider adapter** is a crate that implements `ov_assistant::ModelProvider`
  over `ov-provider-http` and is built into the application (providers loaded at run
  time wait for M11). It is conformant when `ov_provider_http::conformance::check_all`
  passes in its tests (no request on creation; a stalled stream dropped within
  250 ms of cancelling; HTTP failures normalized with `Retry-After` kept and the key
  never in an error; the key in a header, never in a body) and its own exchanges are
  tested on the loopback server: streamed text, tool calls, images, usage, in-stream
  errors, discovery with nothing assumed. Its string literals name no model (a test
  scans the adapters). The desktop then needs one `ProviderKind` and one arm in
  `provider()`.

## Performance

What the assistant's own work costs, beside the model and the services
(`cargo run --release -p ov-assistant --example assistant_bench`; figures of the
development computer in `examples/performance/results/assistant.json`, an order of
magnitude, not reference figures):

| Measure (spec section 16) | p95 here | Requirement |
| --- | --- | --- |
| The workflow brief of the context card, 1000 nodes | 9 ms | card within 50 ms |
| The tool layer around a call (listing, permission, dispatch) | 0.4 ms | under 5 ms |
| Checking an answer's numbers against 250 results of 4 KB | 4.5 ms | (not set) |
| Shaping a history of 500 messages | 0.2 ms | (not set) |
| Saving the conversation after a step, 500 entries (0.65 MB) | 2.5 ms | (not set) |
| Cancelling a stalled provider stream | under 250 ms (adapter tests) | 250 ms |

A call of `list_documents` with a 1000-node document open takes 5.5 ms, of which the
document's brief (its content hash and diagnostics) is 5.9 ms on its own: the time
is the service's, not the layer's. The context card for a dataset names it and its
version only, so its size does not matter.

The window's figures (the sheet's first frame, streaming 100 words a second while
the graph moves, 500 kept entries resumed and scrolled, memory after closing) are
measured by `e2e/assistant-performance.mjs` in graphical CI and written to
`assistant-performance.json` of its output; they are not measured locally.

## Codes

Besides the codes of the tools (docs/mcp.md) and the backend:

| Code | Meaning |
| --- | --- |
| `assistant-unconfigured` | No provider or model is chosen. |
| `assistant-closed` | The assistant was not started for this window. |
| `assistant-busy` | A turn is running; decisions, mode and renaming wait for it. |
| `not-a-folder` | The project folder the assistant would work in is not a folder. |
| `invalid-settings` | `assistant.json` cannot be read. |
| `credential-store` | The system's credential store refused to keep or remove the key. |
| `policy-not-saved` | The project's policy could not be written. |
| `conversation-not-saved` | The conversation file could not be written. |
| `not-in-mode` | The tool is not available in the current mode. |
| `approval-required` | The call waits for the person's approval. |
| `unknown-approval` | A decision for an approval that is not waiting. |
| `duplicate-call` | A consequential call id that was already carried out. |
| `transfer-consent` | Nothing is sent to a remote model before consent for that kind. |
| `budget` | The request could exceed the conversation's limit; refused before sending. |
| `auth`, `not-found`, `rate-limited`, `context-too-long`, `unsupported-input`, `malformed-tool-call`, `network`, `timeout`, `provider-error`, `cancelled` | A provider failure, normalized; the turn ends and the conversation is kept. Nothing falls back to another provider or model. |
| `step-limit` | The steps of one answer were used (the Task Center's failure code for it). |
| `release-limit` | An engineering task released its building reserve twice, or without progress since the last release. |
