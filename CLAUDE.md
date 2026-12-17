# OpenVision — instructions for Claude Code sessions

Open-source industrial machine vision platform (Rust engine and editing
session, Tauri 2 + Svelte 5 desktop editor in `apps/desktop`). Read
`docs/handoff.md`, `docs/architecture.md` and `docs/roadmap.md` before
starting work: the handoff says where the last session stopped, the roadmap
what is implemented and what is next, and `docs/specifications/` what each
milestone must deliver. `docs/product-vision.md` and
`docs/ai-native-architecture.md` give the long-term direction.

## Language and communication

- English always, for everything: conversation with the user (progress,
  questions, approvals, explanations), code, comments, documentation, ADRs,
  commits, pull requests, tests, reviews and interface text. Never switch
  because of earlier conversations, the system locale, the content of a
  resource or a context compaction; only when the user explicitly asks.
- Report achievements, findings, decisions and blockers, concisely. Do not
  narrate commands, tests and small corrections. Full reports only at major
  checkpoints and milestone acceptance.

## Working method

- Implementation first: roughly 70 to 80 % building, 20 to 30 % focused
  verification and documentation. A guideline, not something to measure.
- Verify by risk: visual change → a look or a component test; interaction →
  the relevant frontend tests; Rust → the affected crate; execution
  semantics, resource integrity, numerics or shared infrastructure → the
  broader suites. Finish a coherent group of changes before running these.
- The full lists below run at integration checkpoints and on the final commit
  of a milestone, not after every change. Say which checks ran.
- Do not repeat builds, status checks, reads and logs that say nothing new.
- Performance: measure before large architectural changes, after performance
  work and before acceptance. Record unreliable local timing as a limitation
  and leave it to CI or real hardware; never chase it, never publish it.
- CI does the expensive and cross-platform checks: push coherent increments,
  keep working meanwhile, read results when they are there, do not poll.
- Documentation: decisions, statuses and findings as they come; consolidate
  the rest at checkpoints, and say a thing in one place.
- None of this permits removing or weakening tests, ignoring or hiding
  failures, marking criteria complete that are not, or skipping the final
  verification. A reproducible failure is investigated.

## Commands (run from the repository root)

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p ov-cli -- test examples/foreground-ratio/foreground_ratio.ovtest.json
cargo run -p ov-cli -- test examples/dimensional-inspection/dimensional_inspection.ovtest.json
cargo run -p ov-cli -- test examples/width-tolerances/width_tolerances.ovtest.json
cargo run -p ov-cli -- test examples/component-inspection/component_inspection.ovtest.json
cargo run -p ov-cli -- test examples/fixtured-inspection/fixtured_inspection.ovtest.json
cargo run -p ov-cli -- test examples/vision-studio/part_check.ovtest.json
cargo run -p ov-cli -- test examples/raster-overlays/raster_overlays.ovtest.json
cargo run -p ov-cli -- test examples/inspection-outcomes/inspection_outcomes.ovtest.json
cargo run -p ov-cli -- test examples/multi-component/multi_component.ovtest.json
cargo run -p ov-cli -- test examples/industrial-localization/edge_localization.ovtest.json
cargo run -p ov-cli -- test examples/precision-measurement/precision_measurement.ovtest.json
cargo run -p ov-cli -- test examples/industrial-inspection/industrial_inspection.ovtest.json
cargo run -p ov-cli -- test examples/tensors/tensor_preprocessing.ovtest.json
cargo run -p ov-cli -- test examples/inference/reference_inference.ovtest.json
cargo run -p ov-cli -- test examples/inference/use_model.ovtest.json
cargo run -p ov-cli -- test examples/preprocessing/letterbox_boxes.ovtest.json
cargo run -p ov-cli -- test examples/calibration/planar.ovtest.json
cargo run -p ov-cli -- test examples/calibration/camera.ovtest.json
cargo run -p ov-cli -- test examples/calibration/real_camera.ovtest.json
cargo run -p ov-cli -- test examples/calibration/part_inspection.ovtest.json
cargo run -p ov-cli -- test examples/calibration/refusal.ovtest.json
cargo run -p ov-cli -- test examples/calibration/decisions.ovtest.json
cargo run -p ov-cli -- test examples/calibration/thick_part.ovtest.json
```

All of them must pass at an integration checkpoint and on the final commit of a
milestone ("Working method"). Never report a command as passing without having
run it.

`--workspace` includes the Tauri shell, which embeds the built frontend: run
`pnpm build` in `apps/desktop` first. Without `--workspace` the same commands
act on the headless crates only (the default members).

When anything under `apps/desktop` or a type crossing the frontend boundary
changes, also run from `apps/desktop`:

```sh
pnpm check
pnpm test
pnpm build
pnpm tauri build --debug --no-bundle && pnpm e2e   # Windows; needs `cargo build -p ov-cli`
```

Generated files are never edited by hand:

```sh
cargo test -p ov-session --features ts export_bindings               # src/lib/bindings
cargo test -p ov-calib-studio --features ts export_bindings          # src/lib/bindings (the studio's)
cargo test -p ov-eval --features ts export_bindings                  # src/lib/bindings (datasets, studies)
cargo test -p ov-train --features ts export_bindings                 # src/lib/bindings (training)
cargo test -p ov-optimize --features ts export_bindings              # src/lib/bindings (optimization)
cargo test -p ov-workbench --features ts export_bindings             # src/lib/bindings (recordings, experiments, previews, tasks)
OV_UPDATE_FIXTURES=1 cargo test -p ov-cli --test frontend_fixtures   # src/test/fixtures
```

## Architectural invariants

1. Dependency direction: `ov-core` ← `ov-expr` ← `ov-engine` ← `ov-session`
   ← applications (`ov-cli`, `ov-desktop`). `ov-expr` depends on `ov-core`
   only and knows nothing about workflows. `ov-session` must not depend on
   Tauri or on any extension. Extensions (`ov-std`, anything under
   `examples/extensions/`) depend on `ov-core` **only**. `ov-engine` must not
   depend on any extension, on Tauri, or on a GUI.
2. No node or type is special-cased in `ov-core` or `ov-engine`. Built-ins
   register through `Extension`/`Registrar` like third-party code. If the
   engine needs to know a node type id, the design is wrong.
3. The engine owns workflow semantics; frontends only edit and display. The
   frontend keeps no workflow model: it sends `EditCommand`s and replaces its
   state with the returned `DocumentState`. No per-node-type frontend code.
4. Identifiers (`TypeId`, `NodeTypeId`, `PortId`, `NodeId`, `InterfaceId`) are
   stable and never derived from display names. Renaming one is a breaking
   change that needs a migration.
5. Workflow files are semantic only — no editor layout — and versioned via
   `format_version`. Changing the schema means bumping the version and adding
   a migration in `Workflow::from_json`.
6. Images never pass through JSON. `Value`'s `Serialize` emits metadata only.
7. Images are immutable and shared (`Arc`); nodes never mutate inputs.
8. Node `Capabilities` are binding: never add an optimisation that drops or
   reorders side-effecting nodes.
9. A rejected part (valid `false`) and an invalid inspection (failed run,
   `Validity::Invalid`) must stay distinguishable.
10. AI-readiness: people, programs and AI agents use the same backend. Every
    operation exists in `ov-engine` or `ov-session` with a headless test
    before (or without) a UI for it; changes are `EditCommand`s; whatever is
    registered is described in the catalog (a missing description fails
    `everything_in_the_catalog_is_described`); diagnostics and errors have
    stable codes. The canonical workflow format stays the source of truth:
    model-oriented views are derived from it. No model provider in the core,
    and nothing may require one. See `docs/ai-native-architecture.md`.

## Conventions

- `unsafe` is forbidden workspace-wide; `unwrap`/`expect` are denied by Clippy
  outside tests. Return structured errors (`thiserror`) instead.
- Deterministic output: use `BTreeMap`/`BTreeSet` for anything serialized or
  that affects execution order.
- New diagnostics get a stable kebab-case `code`; list it in
  `docs/execution-model.md`.
- Every new node gets unit tests; every new engine behaviour gets a test in
  `crates/ov-engine/tests/engine.rs` using only public APIs.
- Add dependencies sparingly; licences must be Apache-2.0 compatible. Record
  them in the table in `docs/development.md`.
- Significant decisions get an ADR in `docs/adr/` (context, alternatives,
  decision, consequences, open questions).
- Keep docs honest: update the status in `docs/roadmap.md` in the same change
  that alters it. Never describe planned behaviour as implemented.
- `docs/roadmap.md` has one table per milestone and the row numbers repeat:
  select a row by its section, never by `| 9 |` alone.
- The engine calls extension code during a run only through `catch_unwind`
  (`Node::execute`, expression functions). A new call site must be contained
  too or added to "Not contained" in `docs/adr/0017-panic-containment.md`.
- The example extension is the proof of the SDK: a new SDK capability is not
  done until `examples/extensions/ov-ext-example` uses it with `ov-core` as
  its only dependency.
- Structured operations (a call of a subgraph; later branches and loops) are
  node kinds of the workflow format (`NodeKind`), not registered nodes. The
  compiler derives a `NodeDefinition` for each one, and frontends draw them
  from `DocumentState::definitions` with the generic renderer. Adding a kind
  means: `NodeKind`, `NodeDocument` and both conversions, the derived
  definition, a nested `Executor` per body through `ops::Body`,
  `NodeKind::bodies` (roles equal the labels of `NestedRun`),
  `ov_engine::operations`, and `docs/control-flow.md`.
- Frontends learn which subgraphs a node runs from `DocumentState::bodies`
  and which operations exist from `Catalog::operations`; they never read
  `if`/`match`/`call` out of a node.
- A graph command applies to a subgraph through `EditCommand::Within`; never
  add a second variant of a command for subgraphs.
- Every loop is bounded: a new repeating operation requires its bound in the
  file format, charges `Shared::charge_iteration` per iteration, checks
  cancellation per iteration and records runs through `Host::record` so
  that reports stay bounded.
- State is strict, effects are not: an unordered access to a state variable
  is an error (`check_state_order`), unordered effects are a warning. Do
  not weaken the first or turn the second into an error without a
  migration for existing workflows.
- What an effect acts on comes from the host as a resource
  (`RunOptions::resources`, `Session::set_resources`), never from a name in
  the workflow. `ov-session` and `ov-engine` know no resource type.
- A node that acquires something for a run releases it in `Node::end_run`;
  a structured operation passes `end_run` on to every `Body` it owns.
- A patch operation is an `EditCommand`: never add an operation that only
  patches have. `Session::check_patch` takes `&self` and must stay unable
  to change the session; a patch has no default validation policy.
- A command that changes what an identifier is called rewrites every
  reference, including those inside expressions
  (`ov_engine::rewrite_expression`); never edit expression text with
  string replacement.
- The frontend sends document changes one at a time, each with the
  revision it shows (`AppModel.#inOrder`); do not call `applyEdit`,
  `applyEdits`, `undo` or `redo` of the backend around it. Several
  commands that are one change for the person go as one batch.
- What an editor may change about a structured operation comes from
  `DocumentState::body_choices` and is sent as `set_body`; the frontend
  does not build `NodeInstance`s for operations.
- An ordinary save never replaces a workflow file another program
  changed (`externally_modified`); overwriting is an explicit, separate
  call. Every writer of workflow files uses `ov_engine::write_replacing`.
- `ov … --json` prints exactly one JSON document on stdout with `schema`
  and `schema_version`, also on failure; text for people goes to stderr.
  Exit codes: 0 yes, 1 carried out and the answer is no, 2 could not be
  carried out. A new command follows this (`docs/machine-interface.md`).
- The compact projection and `inspect` are derived and read-only: never
  add a parser for them or let anything but the workflow file be written
  back.
- A trace is bounded and never cuts the way to a failure: what records
  runs goes through `Host::record`, which keeps failed runs at every
  level. Exclusive time subtracts every nested run, recorded or not.
- The frontend reads nested results by following `NodeReport::nested`
  (`graph/trace.ts`); it shows counts as progress, never a percentage.
- A run stopped by a budget or by cancellation is invalid and is never
  caught: keep `NodeErrorKind::is_recoverable` false for both.
- OpenCV stays optional (ADR 0034, docs/opencv.md): nothing but
  `ov-opencv` names it, the default build links no native library, and
  no `Mat` or native object leaves the extension. An OpenCV node is listed
  in `crates/ov-opencv/coverage.json` (a test checks it). Builds with
  OpenCV: `. native/opencv/env.sh`, then `--features opencv` on the
  application (`native` on `ov-opencv`); its scenarios `e2e/opencv.mjs`
  and `e2e/localization.mjs` are not part of `pnpm e2e`: run them with
  `pnpm e2e:opencv` (needs `cargo build -p ov-cli --features opencv`).
- ONNX Runtime stays optional (ADR 0048, docs/onnxruntime.md): only
  `ov-onnx` names it, through `ort` with `load-dynamic`; nothing native is
  linked and nothing is downloaded at build or run time. Builds with it:
  `native/onnxruntime/fetch.sh` once, `. native/onnxruntime/env.sh`, then
  `--features onnx` on the application (`runtime` on `ov-onnx`); its suites
  `examples/onnx-inference/{onnx_inference,classify_brightness,detect_parts,segment_parts,inspect_anomalies,locate_marks,match_parts,compare_precision}.ovtest.json`,
  `examples/hybrid-ai/ai_localized_measurement.ovtest.json`,
  `examples/extension-decoder/decide_by_margin.ovtest.json`,
  `examples/calibration/defect_area.ovtest.json`,
  `cargo test -p ov-cli --features onnx --test hybrid` and
  `cargo test -p ov-onnx --features runtime` need that build;
  `examples/hybrid-ai/segment_and_measure.ovtest.json` needs
  `--features opencv,onnx` (both env scripts). The desktop scenarios
  `e2e/onnx.mjs` (Model Manager, exact versions, examples and a dataset
  against the CLI) and `e2e/dataset-studio.mjs --prompts` (pointing at things
  with a constructed model and, if `node fixtures/pretrained/fetch.mjs
  mobilesam` fetched it, with MobileSAM) are not part of `pnpm e2e`: run them with
  `pnpm e2e:onnx` after `pnpm tauri build --debug --no-bundle --features onnx`
  and `cargo build -p ov-cli --features onnx`. The test
  models are generated (`cargo run -p ov-onnx --example make_fixtures`),
  never edited by hand. The optional WebGPU execution provider
  (ADR 0060): `node native/onnxruntime/fetch-ep.mjs webgpu`, then `env.sh`
  sets `OV_ONNXRUNTIME_EP_WEBGPU`; a non-CPU session runs every node there
  or is refused; `verify.mjs devices` checks it. The portable Windows
  package: `node native/onnxruntime/package.mjs` then `smoke.mjs`
  (docs/onnxruntime.md). Security notes: docs/security-review.md.
- OpenCV nodes are generated from `crates/ov-opencv/nodes.json` (ADR 0037,
  docs/opencv-node-generation.md); `src/generated.rs`,
  `tests/generated_nodes/cases.rs`, `coverage-report.json` and
  `docs/opencv-coverage.md` are never edited by hand:
  `OV_UPDATE_GENERATED=1 cargo test -p ov-opencv --test generation`.
  A neighbourhood operation lends images with `interop::lend` (padded rows
  copied); `lend_pointwise` only for operations that read no neighbour.
- Datasets and studies (ADR 0066 to 0068): an operation exists once, in
  `ov_eval::service`; CLI, MCP and desktop only pass requests on. Frozen
  versions never change. What a workflow or model made is ground truth only
  after a person accepted it (`Annotation::is_truth`); nothing lets a program
  do that. A metric that cannot be computed is undefined with its reason, never
  0. Expected values in `ov-metrics` tests come from a publication, by hand or
  from a second implementation (`REFERENCES.md`).
- Training (ADR 0070 to 0072, docs/training.md): an operation exists once, in
  `ov_train::service`. The service chooses and prepares the data; a backend
  never sees a locked partition and no frontend names an architecture. A
  training metric promotes no model: OpenVision proves the file with its own
  runtime, a study evaluates it, a person releases it. A number (`t0001`,
  `m0001`, `e0001`, `s0001`) is never given twice (`ov_data::Numbered`).
  Nothing outside `training/torch` knows Python or PyTorch, and nothing may
  require them. Its tests: `cargo run -p ov-cli --features onnx -- train setup
  openvision.torch --yes` once, then `python -m unittest discover -s tests` in
  `training/torch`, and `OV_REQUIRE_TRAINING=1 cargo test -p ov-cli --features
  onnx --test training` (about a quarter of an hour; also in CI).
  `architectures.json` is generated (`OV_UPDATE_GENERATED=1` with the worker's
  tests). Real trainings: `examples/model-training`, results in `results/`.
- Performance (ADR 0073 to 0076, docs/performance.md): an optimisation that must
  not change results is proven with `examples/performance/equal.mjs` (no
  tolerance) and measured with `measure.mjs` on release builds of one day with
  nothing else running; raw numbers stay in `results/`. A node that reads a file
  names it (`ExecContext::depends_on`), also the files that file refers to, or
  its result goes stale in a cache. Threads come from `ov_core::threads`; a
  library with threads of its own is counted with `occupy`.
- Optimization, recordings, experiments, tasks (ADR 0077 to 0080): an operation
  exists once, in `ov_optimize::service` or `ov_workbench`. A search never sees a
  locked partition and changes no workflow; taking a result over is a person's
  decision and one patch. A recording is looked at without running anything;
  what it does not hold is said to be missing. Work that takes long goes through
  `ov_tasks::tracked`.
- In the desktop everything that replaces the document goes through
  `AppModel.#inOrder`; a gesture in progress is transient state of the window.
- Interface (docs/ux/README.md, "The window" says where a new thing goes): a change adds no
  permanent panel and no permanent toolbar button, shows essentials first and
  folds the rest away, keeps meaning out of components, makes one gesture one
  command and one undo step, and never shows a late answer for something else.
  Answer the review questions there in the pull request.
- Product design, permanent from M9.25 on (docs/ux/design-system.md#controls): no
  control looks like the browser's (`components/ui`, guarded by `native.test.ts`),
  and there is one component per task, not one per studio. Design around what the
  person wants to do, not around the structure behind it: essentials first, the
  rest folded but saying what is set; never configure several things at once
  without need; one option is a value, not a list. Saved, default, overridden,
  effective and previewed values stay distinguishable and exact. Keyboard, focus
  and names are part of a component. Wording is professional English. A change is
  reviewed as the whole way a person goes, in light and dark, narrow and wide,
  with its popups open.
- AI assistant (M9.5, docs/specifications/m9.5-integrated-ai-engineering-assistant.md,
  ADR 0087 to 0091): every agent tool lives once, in `ov-agent`, for MCP
  clients and the embedded assistant alike; no adapter implements a tool, a
  permission or a confinement of its own. Permissions, approvals, budgets and
  person-only decisions are enforced by `ov-agent` and the services, never by a
  prompt; no tool changes a mode, grant, budget, root or transfer permission. HTTP
  and provider SDKs only in provider crates; no model id hard-coded; keys only in the
  platform credential store, never in a file, log, conversation or diagnostic;
  nothing is sent at startup and nothing leaves the computer without the person's
  consent for its kind. What the assistant changes is a proposal until a person
  accepts it (one revision, one undo step). A value an answer states as measured
  comes from a tool result; an LLM's visual estimate is never a measurement. Mock
  providers test orchestration only and are never presented as a model's work; CI
  needs no key. A request type an agent sends derives its schema (`schema`
  feature, `schemars`) next to `ts`, and its doc comments are written for an agent
  reader (units, frames, what a path is relative to); `ov_agent::schema` checks
  every catalogued example against it (ADR 0092). Never hand-write a request schema.
- Do not install system packages or publish releases without being asked.

## Git workflow

Development happens in temporary cloud containers that can be recycled at
any time, so committed work is only safe once it is pushed.

- Always develop on a dedicated feature branch (`claude/<topic>`).
- You are authorised to create and push feature branches to
  `UnknownAPI/OpenVision`, and to open **draft** pull requests for review.
- Commit meaningful, coherent increments; push completed increments
  regularly, and always push the current feature branch before ending a
  session or at a milestone checkpoint. Then check that the remote branch
  holds the latest commit (`git ls-remote origin <branch>` equals
  `git rev-parse HEAD`).
- Routine commits and pushes to the current feature branch need no
  confirmation.
- Never push directly to `main`, never force-push. Merging into `main`,
  deleting remote branches and publishing releases need the user's explicit
  approval.
- Never commit credentials, secrets, build caches (`target/`,
  `node_modules/`, `dist/`) or generated binary artifacts.
- Keep `docs/handoff.md` current at each push that ends a session or an
  increment: branch, state, next task, unresolved issues.

## Environment notes

- Developed on Windows and in Linux cloud containers; build paths in tests
  with `Path::join`. In the Linux container the Tauri shell does not build
  (GTK/WebKit system libraries are missing) and `pnpm e2e` needs Windows:
  run the headless commands and `pnpm check/test/build` there, and record
  in the roadmap evidence which platform verified what. Do not claim the
  `--workspace` commands or e2e passed when they were not run.
- In the cloud container pnpm runs through corepack without a global
  install: `COREPACK_ENABLE_DOWNLOAD_PROMPT=0 corepack pnpm <command>`.
- pnpm 12 and Node 24 are installed on the development machine (pnpm was
  installed for the desktop increment, with the user's authorisation). Ask
  before installing anything else globally.
- `@tauri-apps/*` npm packages must stay on the same minor version as the
  Rust `tauri` crates, or `tauri build` refuses to run.
- shadcn-svelte's generated `tabs`, `switch` and `select` did not work with
  the installed primitives; native controls are used instead. Check a
  generated component in the running app before relying on it.
- Svelte Flow invokes `onselectionchange` inside one of its effects: wrap
  model access in `untrack` there (see `GraphCanvas.svelte`).
- `pnpm e2e` runs thirty-six scenarios (`assistant.mjs` the assistant answered by a scripted fixture: a node explained, a proposal reviewed, accepted and undone, the conversation kept; `sizes.mjs` the window at four sizes, scales 1 and 2, light and dark; `keyboard.mjs` a way through the window by the keyboard alone; `journeys.mjs` ways through several parts: a node explained, a change compared and committed, a sample of a study carried to the debugger; `picture.mjs` looking, drawing, painting and stepping at the pace of a hand; `window.mjs` the window itself: panels, keys, folder, tabs, opened again; `placing.mjs` a node from the library to the graph; `wiring.mjs` connections let go of in empty space, what belongs to a node, back and forth; `interaction.mjs` measures how the window
  follows the hand, docs/interaction-performance.md; `engineering.mjs` covers profile, cache, trying values,
  debugger, recordings; `optimization.mjs` a search, comparison, choice and stopping; `app.mjs` is their shared helper; `dataset-studio.mjs` annotates and
  evaluates a dataset; `training.mjs` trains, compares, exports, evaluates and
  opens a model with the example backend, and chooses samples; `datasets.mjs` answers file dialogs
  through `OV_E2E_DIALOG_ANSWERS`; `hidpi.mjs` covers device-pixel ratios 1, 2
  and the system's own at odd and even window sizes; `roi-editing.mjs` and `large-image.mjs`
  drive the image viewer through the read-only test interface;
  `debugging.mjs` pauses and steps a debug run; `segmentation.mjs` checks per-component outcomes, blob
  overlays and label images; `measurement.mjs` the find tools' dimensions, overlays and caliper profile plots; `inspection.mjs` the M6 industrial-inspection demonstration against `ov run`; `inference.mjs` a model on the example reference backend and the tensor window; `rasters.mjs` covers raster
  overlays, linked views of a resized image and measurements; `vision-studio.mjs` is the
  M5 demonstration, started with a dataset as second argument). The connection-drag step of the first has
  timed out intermittently with no known cause; it prints the page state when
  it does. Rerun once before treating it as a regression.
- On Windows a running `openvision-studio.exe` (one the user opened, too) locks
  the file, and `pnpm tauri build` then fails with "Access is denied". Do not
  close it; a running executable can be renamed aside before building.
  Check build exit codes: piping a build through `tail` hides a failure.
