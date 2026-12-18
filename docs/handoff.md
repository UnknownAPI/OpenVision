# Handoff

The state of development for the next session. Update it at every push that
ends a session or an increment.

Last updated: 2026-12-17 (M9.25 stabilized, owner acceptance package in [m9.25-owner-acceptance.md](m9.25-owner-acceptance.md), waiting for acceptance on `claude/m9.25-product-experience-redesign`, draft PR #12; the release pipeline on draft PR #13).

## M9.5 now (2026-12-18, ready for the real-model campaign; no real model has used it)

- **Later on 2026-12-18** (owner: complete M9.5, then a substantial real-model campaign with
  more credits; ask before spending): images kept by reference, `point_out` and proposed
  constants drawn in the picture, numbers in answers checked against tool results, each step
  saved as taken and resumed conversations saying what was left, performance measured
  (`assistant_bench`; `e2e/assistant-performance.mjs` in CI), design-system pass, and the
  campaign made ready: why recorded agents explored instead of building (97 % of calls before
  the first building call; examples and methods now reachable through `find_learning` /
  `copy_example`), `ov-assist` (the assistant without a window), eleven tasks, a protocol and
  a budget of USD 130 in four phases ([m9.5-real-model-campaign.md](m9.5-real-model-campaign.md)).
- CI on `e3c7dca` found two faults, fixed locally in `669fb49`: a reserved path refused as
  such on case-sensitive file systems, and the properties' sheet animating again when put
  away. Pushing is held until the Windows desktop job of run 50262741156 has finished (each
  push cancels the run before it, which is why no earlier run of this branch completed).
- Next: push; read that run's graphical results and screenshots; phase 1 of the campaign once
  authorized; then the phases it leads to, the fixes they call for, and the final acceptance
  report.

- **2026-12-18, the owner's directive to finish the interactive assistant** (no paid
  requests; USD 2.20 kept; PR #14 stays unmerged until the final acceptance review):
  - Providers: `ov-provider-http` (shared transport, loopback server, conformance
    kit), the OpenAI-compatible adapter moved onto it, `ov-provider-anthropic` and
    `ov-provider-gemini`; the setup chooses the service and lets the person declare
    capabilities and prices an address does not state (shown as declared).
  - Privacy: no tool writes in a project's `.openvision` (`path-reserved`); a
    project's policy can forbid remote models (`.openvision/assistant.json`, window
    only, fails closed); *Privacy* lists what was sent; a sentinel-key test.
  - Recovery: retries only before an answer began; the window says what each
    failure means and offers the way on.
  - Conversations: rename, export to Markdown, delete with confirmation; a resumed
    conversation says which workflows changed since it read them; paths shown
    relative to the project.
  - Entry points: *Improve this node…*, study results, training experiments,
    calibration results, the profile's slowest part; the sheet floats beside the
    studios; a question asked during an answer waits in the field.
  - Contracts: extension agent tools reach the assistant in every mode; a permitted
    tool of an unlisted group was wrongly refused under grouped listing (fixed).
  - Everything with fixtures only. Autonomous engineering stays unverified; no
    adapter has met its real service.
- Next: the remaining unimplemented ledger rows (pinned image references, region
  previews for the assistant, unverified numbers in answers, regions proposed in the
  viewer, the experiment-mode budget across tasks, performance measurements), the
  graphical CI run of `e2e/assistant.mjs`, then the request for a paid integrated
  demonstration and the final acceptance review.

### 2026-12-17 (the assistant in the window; benchmark closed, end goal unmet)

- **Phase 2 and the first slice of phase 3 built** after the owner's directive to
  build the provider infrastructure and the native assistant without further paid
  requests (USD 2.20 kept): `ov-provider-openai` (OpenAI-compatible, streaming, tool
  calls, images, usage and cost, cache breakpoints, cancellation, discovery; tested on
  constructed exchanges over loopback), the desktop host on the person's live
  documents (sessions shared with the tool layer), and the assistant sheet in the
  window: conversation, step lines, proposal cards with both sides of each change,
  Accept / Reject as one undo step, approvals, consent, modes, history, provider setup
  with the key in the credential store. Described in [assistant.md](assistant.md).
  Verified with fixtures only: `pnpm test` 830, `ov-assistant` 24, the adapter 9;
  `e2e/assistant.mjs` (scripted fixture provider) is written and in `pnpm e2e`, not
  yet run (graphical CI only). No real model has used the assistant; autonomous
  engineering stays unverified.
- Since then: each piece of the assistant's work is a Task Center task
  (`ov_assistant::Activity`); the image in view is attached as a reference whose
  pixels the backend reads (`AgentService::image_for_person`); a proposal is tried on
  a copy before the person decides (`Session::begin_patch_preview`, *Try it*);
  `e2e/assistant.mjs` has its CI step. PR #14's description is current.
- (Then) next: the remaining entry points, the transfer list, phase 6 adapters: done
  on 2026-12-18, above.

### Before the assistant (orchestration built; targeted runs done; the end goal unmet)

- Branch `claude/m9.5-ai-engineering-assistant`, up to date with main after PR #12 (M9.25,
  tag `m9.25-technical-acceptance`); draft pull request for review.
- Delivered for review: [the specification](specifications/m9.5-integrated-ai-engineering-assistant.md)
  (52 criteria, seven phases, decisions for the owner in section 23), ADR 0087 to 0091
  (proposed), [the acceptance review](m9.5-acceptance-review.md) (nothing implemented),
  the [VisA-100 benchmark](../evaluation/benchmarks/visa-100/README.md) definition with
  its fixed selection, and the permanent assistant rules in CLAUDE.md.
- Found in the MCP inventory and to be corrected in phase 1: approving a calibration is
  refused to an agent only by a tool description (G1); taking over or deleting an
  experiment, Git commits and downloads are refused only in the MCP adapter (G2).
- Approved by the owner on 2026-12-17 (OpenRouter through the OpenAI-compatible adapter;
  no spending limit beyond the account's credit; the surface and the dependencies).
- Phase 1 begun: G1 and G2 closed in the services (`Decider::Agent` in
  `ov-calib-studio`, `Workbench::for_agent`), G8 corrected; the 79 tools moved into
  `ov-agent`, `ov-mcp` is the protocol adapter, every MCP test passing unchanged.
- **Baseline through MCP done** (2026-12-17, `c24572c`, release build with OpenCV, ONNX
  Runtime and PyTorch on CPU, `google/gemini-4-hydrogen` through OpenRouter): all eleven
  VisA-100 stages, 19 runs, 715 calls, USD 5.45 of the 10 authorized; 4 of 11 stages
  passed (discovery, analysis, training, ONNX verification); no final workflow; the test
  partition untouched. Report, MCP limitations L1 to L9 and prioritized improvements:
  [results](../evaluation/benchmarks/visa-100/results/README.md). The benchmark project
  lives outside the repository at `Documents/OpenVision-benchmark/visa-100-baseline`.
- The owner accepted the baseline and amended M9.5 (spec section 18.1, criteria 53 to 68,
  phase 1b before the surface, ADR 0092 proposed); the amendment awaits approval, the
  derived schemas were authorized at once. API budget raised to USD 20 in total (5.45
  spent): about 2 for targeted checks, 5.50 for the same-model comparison, 5.50 for a
  second model, 1.55 reserve; never repeat the failed baseline before the tools change.
- **Derived request schemas done** (criteria 53, 54 implemented): `schema` features in 13
  crates, `ov_agent::schema` (per-operation schemas, a checker with pointers, a portable
  projection, `parse`), used by the data, training, optimization and workbench tools.
- **Phase 1b (approved 2026-12-17) built and measured.** Batch discovery and edit
  command schemas, capabilities and progressive tool groups, dataset runs
  (`run_samples`), `read_text`, inspection from a model (`create_starter_workflow` with a
  sourced decision, the image as input), the task lifecycle (`begin_task`, refusal of
  repeated malformed calls), engineering guidance, image regions and thumbnails, compact
  import reports, portable schemas (`form: portable`) accepted by a real provider in four
  cases (`schema-check.mjs`, USD 0.35), a scripted proof without a model (`proof.mjs`,
  13 of 13). Ledger rows 53 to 69.
- **Controlled comparison done** (same model, harness, budgets; fresh project
  `Documents/OpenVision-benchmark/visa-100-phase1b`): 7 of 11 stages against 4, refusals
  8 % against 15 %, no harness completion, USD 6.03 against 5.45. The end goal is not
  reached: stages 5, 7, 8 and 11 failed with the call budget spent on reading schemas and
  descriptions; no final evaluated workflow. Report in the results README. Training runs
  need `OV_TRAINING_WORKERS` set to the main checkout's `training/torch` (the worktree
  has no environment).
- **Orchestration built** (owner's directive after phase 1b): engineering tasks as server
  state (`task.rs`: typed completion conditions judged from the project, plan revisions
  with reasons, the next step from the state, a share of calls, money, tokens and time
  kept for building, reported usage), a review band for model inspections
  (`review_margin`), `guidance building` (a measure-and-decide transaction checked
  against the server), and the harness configuration `orchestrated` (progressive tools,
  the images of two calls, usage reported to the task, optional `--cache`) with a
  pre-request guard against the authorization; `harness-check.mjs` checks the harness
  against a fake provider (18 of 18).
- **Targeted runs (stage 5 only), nine:** no workflow saved, with Gemini or with
  `anthropic/claude-sonnet-5.5`. The server's state was right in every run. Both models
  released the reserve and kept reading. Context cost binds: 45 to 60 thousand tokens a
  turn, so USD 1 buys 11 to 15 turns. Caching costs a fifth per cached turn, but the
  progressive listing and image bounding break the cached prefix. Results README,
  "Orchestration and context, targeted".
- Spent: USD 17.80 by the records (17.71 by the account), of the 20 authorized. The
  remaining 2.20 is the contingency; the end-to-end assignment of both models and Gemini
  with `--cache` were not run. The provider refuses long requests at this credit level.
- Next: the approved provider infrastructure and native assistant phases (spec), which
  need no paid runs to build. A stable prompt prefix under progressive listing and image
  bounding, and summaries of old results instead of the results, are the open platform
  questions for context cost. Any further paid run needs the owner's authorization
  beyond the contingency.
- Earlier next (done): the owner's approval of the amendment; then phase 1b in slices: batch node
  definitions and the workflow transaction first, then datasets in runs and imports,
  model to inspection, references, availability, the task lifecycle; token attribution of
  the baseline can start at once (records exist). The macOS ONNX Runtime job on main
  (run 50042860536) was never acquired by a runner, twice: capacity, not a failure.

## M9.25 now (2026-12-17, technically accepted, owner usability acceptance pending)

- **Technically accepted on 2026-12-17; owner usability acceptance pending.** The owner authorized provisional technical acceptance and, to avoid waiting, the merge of PR #12 into main before the integrated CI run 50035402663 and release run 50035393176 on `252c0fc` had finished; their results are recorded in docs/handoff.md when they are in. The final implementation is tagged `m9.25-technical-acceptance` (`252c0fc`); its standard and full builds are kept outside the repository for the owner's review. Still open and not claimed: the owner's review of the audit (P3, P4), the hands-on checklist of the owner acceptance package, the 118 partly verified rows, the independent human usability evaluation (P5, P135, P146, E120), the deferrals to M11 (E68, E105) and E70; the accepted limitations P40 and P127 stand. No manual review by the owner and no human usability validation has taken place.
- M9.5 is specified on `claude/m9.5-ai-engineering-assistant` and awaits the owner's review.

- **Acceptance ledger** ([m9.25-acceptance-review.md](m9.25-acceptance-review.md)), reviewed row by
  row against `11a2733` with a Kinds column (I implementation, T tests, D desktop in graphical CI,
  P performance, H a person): 143 verified, 118 implemented and partly verified, 0 partly
  implemented (P149 closed by CI run 49915231407 on `ae996ed`, all 18 jobs; P150 with this
  handoff), 7 blocked, 2 proposed for deferral; after the owner's decisions of 2026-12-17: 144
  verified, 118 partly verified, 2 blocked (P3, P4 until the owner has reviewed the audit), 6
  deferred (P5, P135, P146, E120 to the usability evaluation before the first stable production
  release, roadmap; E68, E105 to M11); P10 accepted. P24 (an edge on every field, `--field-edge`)
  and P116 (every checkbox the one of app.css) were changed as decided; P40 and P127 accepted as
  they are; E70's folders recorded as deferred. M9.25 is not accepted yet: the owner reviews the
  release build, PR #13 is merged first if authorized, then the integrated branch needs full CI and
  release packaging. On
  2026-12-17 P147 moved to verified (its gap was the green graphical suite, met on `ae996ed`) and
  P33, P46, P137, P138 name the six runs as done, with the runner without a GPU as what remains.
- **Owner acceptance package** ([m9.25-owner-acceptance.md](m9.25-owner-acceptance.md)): the nine
  open decisions with the specification's text and a recommendation each, the 118 partly verified
  rows by kind of gap, a hands-on checklist with links to the CI films, performance and readiness.
- **Fixed in this phase**: connections in large graphs (candidates were quadratic and held the
  session lock: `ov_session::candidates`, off the lock; 1000 nodes 8.08 s to 19 ms; tests in
  `crates/ov-session/tests/large_graphs.rs` and `bench/connecting.mjs` at 50 to 1000 nodes); a
  reopened window waits for the old web view's processes (the 1006 error was the scenario asking a
  page of a window that had ended); the bar with several nodes gives way in ten measured steps and a
  group can be named at every width; a dataset view keeps the picture asked for last
  (`data_show` turns) and lets go of every other; Task Center states tested one by one, and (found by
  `engineering.mjs` on `1801d74`) the Task Center no longer shows a look that a newer one overtook,
  nor the previous look while it opens: a stopped recording was seen as still stopping.
- **CI on `ae996ed`** (run 49915231407): all 18 jobs passed on Windows, Linux and macOS, Desktop
  with all 37 scenarios and the ONNX desktop scenarios (two macOS jobs that got no runner at first
  passed when rerun on the same commit).
- **Performance**: six repeated `interaction.mjs` runs on `0b30a88` all passed; the table with
  median, p95, p99, late frames and run ranges is in
  [interaction-performance.md](interaction-performance.md#six-runs-of-one-commit). Only dragging from
  the library over 1000 nodes has late frames (2 to 3) in every run. CI runner without GPU.
- **Release (PR #13, `44d1046`)**: all six configurations passed in run 49567840993. Nothing
  published or merged.
- **Next**: the owner's hands-on review of the tagged builds and of the audit (P3, P4); M9.5 only after its specification is approved.

## Branches

| Branch | Content | State |
| --- | --- | --- |
| `main` | Milestones 1–9 and the real-world showcase | `6589a4b`: PR #11 (M9), merged 2026-12-14 with the owner's approval, parents `969cf89` and `176bf19`; its tree equals the M9 head; CI run 49227414444 on that head passed 17 of 17 jobs. Before: `969cf89`: PR #10 (M8.5), merged 2026-12-13 with the owner's approval, parents `4ac5953` and `b49ac08`; its tree equals the M8.5 head; CI run 49143801101 on that head passed 17 of 17 jobs. Before: `4ac5953`: PR #9 (M8), merged 2026-12-13 with the owner's approval, parents `af8accd` and `c4222c4`; its tree equals the M8 head; CI run 49090192932 on that head passed 14 of 14 jobs. Before: `af8accd`: PR #8 (M7), merged 2026-12-12 with the owner's approval, parents `c5ea3d0` and `93b3e73`; its tree equals the M7 head; CI run 49002954967 on it passed 14 of 14 jobs. Before: PR #6 and PR #7 were merged on 2026-12-11 with the owner's approval, as merge commits that keep the history. PR #6 (M6.5) is `fcc1616`, parents `019309f` and `201b2d8`; its tree equals the M6.5 head. PR #7 (showcase) is `c5ea3d0`, parents `fcc1616` and `bdf35d3`; its tree equals the showcase head. CI on 201b2d8 (run 48888775805) and on bdf35d3 (run 48892278139) passed 14 of 14 jobs, and so did CI on `main` at `c5ea3d0` (run 48896250797, first attempt). |
| `claude/m9.25-product-experience-redesign` | Milestone 9.25 | from `main` at `6589a4b`, the baseline commit of M9.25; draft pull request; merging it needs a separate approval |
| `claude/m9-performance-engineering-optimization` | merged work (PR #11) | still on the remote; deleting it needs the owner's approval |
| `claude/m8.5-model-training-active-learning` | merged work (PR #10) | still on the remote; deleting it needs the owner's approval |
| `claude/m8-dataset-annotation-validation` | merged work (PR #9) | still on the remote; deleting it needs the owner's approval |
| `claude/m7-baseline` | merged work (PR #8) | still on the remote; deleting it needs the owner's approval |
| `claude/m6.5-deep-learning-inference`, `claude/real-world-industrial-showcase` | merged work (PR #6, PR #7) | still on the remote; deleting them needs the owner's approval |
| `claude/m6-classical-vision` | merged work (PR #5) | still on the remote; deleting it needs the owner's approval |
| `claude/m5-vision-studio` | merged work (PR #4) | still on the remote; deleting it needs the owner's approval |
| `claude/m4-spatial-foundations`, `claude/m4.1-quantities-geometry`, `claude/m4.5-agent-access` | merged work | still on the remote; deleting them needs the owner's approval |

## Where things stand

- **M9.25: the approved window is being completed** (2026-12-14, checkpoint B). In the
  application: round sheets on the graph, panels in pixels with wide handles, Ctrl K, tabs, two
  workflows beside each other, a Project Explorer on the index, and a window that is found again
  as it was ([ADR 0081](adr/0081-several-documents-in-one-window.md), [ux/README.md](ux/README.md#the-window)).
  The library and the way of a node from it into the graph are new
  ([design-system.md](ux/design-system.md#placing-a-node)): `insertion_offer`, `followers` and
  `apply_edits_moving` in the session, `graph/carry.svelte.ts` and `graph/propose.ts` in the window.
  Checked by component tests and `pnpm check:window` (a page, not the application).
  **Latest increment** (2026-12-14): connections that end nowhere or at a port they do not fit
  (`wire_ends`, `conversions`), what belongs to a node (`reach`), a graph put in order
  (`arrangement`), back and forth (`shell/way.svelte.ts`), arrangements of the window by name, and
  a preview beside what was before it ([design-system.md](ux/design-system.md#wires-and-finding-ones-way)).
  Tested in the session, as components and in a page; `e2e/wiring.mjs` is new and **not yet read in
  CI**.
  **After it**: keys a person can change, more room around things, less movement also where a
  script moves the view (`shell/motion.test.ts`), and shapes that were measured or annotated
  carried to properties and to samples (`Session::shape_values`).
  **Latest** (same day): the design review of the whole application the owner asked for. One set of
  controls drawn by the window and none by the browser, classes, properties, inputs, studies,
  searches, trainings and proposals designed around what a person decides, standard names for
  metrics, professional wording. Rules: [design-system.md](ux/design-system.md#controls) and
  `CLAUDE.md`; what was found and what is open: [surfaces.md](ux/surfaces.md). Looked at in pages
  and tested as components; **the application has not been read in CI with it, and no person has
  judged it**. CI run 49381878328 on `cb868bd` failed in two Windows scenarios: `picture` found a
  fault of the window (keys without effect after a button, corrected), `wiring` read the state
  from a menu that *Only the graph* puts away (it reads it above the graph now).
  Run 49401191007 on `1c05fee` was replaced by the next push; before that its ONNX scenarios failed:
  eight scenarios knew the chosen node by a line the inspector no longer has. It says its node and
  type as data now (`data-node`, `data-type`), and the scenarios read that. **Not yet read in CI.**
  Run 49406638301 on `a3820bd` (the first that ran to its end since the review began): 14 of 17 jobs
  passed. `picture` found a fault of the dataset service (a shape was compared by how its numbers
  are written), corrected with a test; `dataset-studio`, `training`, `optimization` and `window`
  read words that had changed; `wiring` expected a node that its own step had cut off; on macOS a
  test of the thread budget counted threads other tests of the process had taken and has a process
  of its own now (`crates/ov-core/tests/threads.rs`). The steps after those have **not run yet**.
  Next: what surfaces.md has open.
  **Newest** (2026-12-15, `f36ae69` to `3774080`): the user asked to validate the real application
  before more redesign. The recorded run of the **built application** in graphical CI on `27e978a`
  (Recordings 49512665268) passed 16 of 19 scenarios; the three failures (graph-editing lost the note
  tool with several nodes chosen, journeys measured a place before its list opened, window toggled
  properties with nothing chosen) are corrected in `383d8d9` and are to be read again. Since then:
  properties linger 250 ms, can be **pinned or put away** (Ctrl Shift B), and move the graph only
  when they cover the choice, only on the side that shrank, never during a press, drag, wire or
  carry and never back (`graph/uncover.ts`); the bottom bar keeps Run, Debug, Live, undo, status,
  find and note in place and only zoom/fit/map give way to the arrange tools; what folds away is in
  **More tools**; **Live** shows unavailable, off, idle, pending, running, cancelling and failed from
  the model's state; Option and a digit work on a Mac; the calibration tab survives place switches;
  the node in the hand **unfolds from its head** and says its name when the graph is far away; the
  graph no longer draws over the top bar; **places can be contributed** (`contributePlace`).
  New real-app evidence comes from `e2e/sizes.mjs` (four sizes, scales 1 and 2, light and dark;
  in both CI jobs) and from `interaction.mjs` measuring the library drag on 1000 nodes and during a
  run. Later the same day (`175ef78` to `e25a2b0`): Ctrl F finds a node; `e2e/keyboard.mjs` goes
  through the window without the pointer; what the recorded pictures of `04d02a4` showed was
  corrected (notices over the breadcrumbs, notices moving the studios, a stale count of a running
  optimization, a failed picture preview that said nothing, graph text in the gaps between sheets);
  scenarios that looked for a dot in the Save button now look at the tab's "Not saved"; the
  popups check stopped at its own start button; a panel resize stored the viewport at every
  frame (the late frames at 1000 nodes), now once. Recorded run on `04d02a4`: 18 of 20 passed
  (picture, window). **The scenarios sizes, keyboard and the changed ones have not run yet.**
  Checked locally by 699 component tests and `pnpm check:window`.
  **Before it** (2026-12-15, after `6783dbd`): the window has fewer islands, as the user asked. One
  bar at the top on the window's ground holds the **place switch** (Workflow, Datasets, Calibrate,
  Learning Center; Alt 1 to 4), the document tabs (the active name opens the file menu), Save and
  the tasks; it is the same in every place. The panel's view row became a **switch** with groups,
  hints and counts; **Inputs, Variables and Outputs are views of their own** (Ctrl 2 to 4), the
  Overview shows them as three cards. The **properties come with a chosen node** and go without
  one (no toggle; the chosen node is moved into sight if they cover it). **One bar below the
  graph**: Run, Debug, **Live** (a custom switch, also in the viewer header), undo, status, find,
  note, zoom, map; with several nodes chosen it is the group and arrange tools instead. Zoom has
  keys now (Ctrl =, Ctrl -, Ctrl 0) and the bar folds labels and secondary buttons when narrow.
  Found on the way: `useSvelteFlow().zoomIn` acts on a stale store, so zoom goes through
  `setZoom` (`zoomGraph`). A place switch opens by itself while a study result is carried. Checked
  by 680 component tests and `pnpm check:window`; the CI scenarios were adapted by reading
  (`e2e/cdp.mjs` looks through the panel views for what it cannot find) and **have not run**.
  Not judged by a person.
  **Before it** (2026-12-15, `6482eb4` to `e223536`): inputs and outputs of a workflow arranged,
  grouped and renamed; the **Learning Center** as a place of its own with learning paths, method
  comparisons, computed figures, a parameter reference per node and revised algorithm notes
  ([learning.md](learning.md), [ADR 0085](adr/0085-learning-center.md)); node descriptions rewritten
  and audited against their code (one fault found and corrected: Tolerance 255 was refused by
  golden and surface inspection). Checked by `tests/learning.rs`, the crates' tests, two example
  suites, 671 component tests and pages; **not yet read in CI, not judged by a person**.
  `e2e/journeys.mjs` reads a node page through `learn-page`, which still exists. Open: a CI step
  through the Learning Center and through arranging inputs; keyboard-only journeys; node
  descriptions outside the pages with notes are terse but were not audited one by one.
  **Before it**, three things that belong together:
  *A shape and its place.* Equal size is no relation any more. `ov_session::carry_shape`,
  `Session::place_shape` and the operation `carry` of the dataset service relate two pictures by
  what they are, or say what is missing and what a person may assume
  ([design-system.md](ux/design-system.md#carrying-things)). On the way a fault was corrected:
  `shape_values` gave pixel numbers in the name of the frame for a crop or a resized picture.
  *One journey through a dataset.* The operation `journey` of the training service counts what
  is done and what waits; the window leads there, back from there (`DataModel.place`, `stand`,
  `follow`, `annotateAmong`; `Alt Left` too), and from what a study got wrong to the next
  samples, from a new version to training and evaluation
  ([dataset-studio.md](dataset-studio.md#three-ways-in-one-service)).
  *Files.* Closing asks *Save*; the Project Explorer makes workflows and datasets and lists
  what a folder needs from outside.
  Tested in session, services and as components; looked at in pages. **Not yet read in CI**;
  `e2e/picture.mjs` puts a shape on another sample, asked and answered, and has not run yet
  anywhere. Next: a shape to a property of a workflow in a scenario, a film and a measurement
  of one way between two parts, the keyboard alone through the whole window, hover, pressed and
  cancelled states in one review.
  CI: run 49368191011 on `7c7e55d` failed in three Windows scenarios; three macOS jobs were
  cancelled, the others passed. `wiring` read the revision from a part that *Only the graph* puts
  away; the canvas says it now. `window` wanted to rename a picture an experiment names, which is
  rightly refused; it checks the refusal and then renames. `journeys` typed the subject of a commit
  with a helper that ends with Enter, and so committed before it was asked to: it types now without
  it. Recordings run 49368177807: a page was asked while it was still being opened. All four were
  faults of the scenarios; the corrections are still to be read in CI. The three runs before
  (49338157835, 49358441994, 49361840282) are covered by these corrections and those in `975eedf`
  and `7c7e55d`.
  **Before it** (same day): the Task Center (`src-tauri/src/tasks.rs`, [tasks.md](tasks.md)),
  the Learning Center ([learning.md](learning.md), [ADR 0082](adr/0082-learning-as-contributions.md)),
  Git as it is installed ([version-control.md](version-control.md), [ADR 0083](adr/0083-git-as-it-is-installed.md)),
  samples and results carried between the parts of the window
  ([design-system.md](ux/design-system.md#carrying-things), `sample_inputs`), and ten of the known
  problems corrected. Tested headless and as components; `e2e/journeys.mjs` is new and **not yet
  read in CI**.
  **Before that** (same day): what changed in a document, said and taken back one by one
  (`Session::changes`, `panels/Changes.svelte`); renaming with all references
  (`ProjectIndex::rename`, [projects.md](projects.md)); debugging at the node
  ([debugging.md](debugging.md)); unsaved changes set aside as an experiment, run on both sides
  and taken over ([experiments.md](experiments.md)). Tested headless and as components; `window.mjs`
  has new parts for changes, experiment and renaming, **not yet read in CI**; the marks at the
  nodes have no scenario of the application yet.
  CI run 49327682617 on `e60c9eb`: two Windows steps failed, the macOS jobs got no machine. `measurement`: a fault of the window, the
  edges under a plot had lost a digit; corrected. `picture`: the scenario compared the order of keys
  of a file, not only its values; corrected. Both corrections are still to be read in CI.
  CI run 49264591568 on `14d4949`, the first whose Windows scenarios got far into the new window: most
  passed; eight failed, and the OpenCV one. Two causes were faults of the window, corrected since: the
  value under the pointer wrapped the line below a narrow picture and moved the picture (seven
  scenarios), and *fit view* left no room beside the graph (the graph library reads a number as
  pixels). The last was a tolerance of `interaction.mjs` in the wrong unit. **The runs on the commit
  with these corrections and with `e2e/placing.mjs` are still to be read.**
  Run 49280445724 on `ab89576` passed everywhere but in four Windows scenarios. `calibration`: the
  measure panel moved the picture; it no longer does. `placing`: the canvas panned while the hand only
  crossed its edge; it now waits 180 ms. `interaction`: the scenario added a second node. `inspection`
  timed out on its overlays, cause unknown; it now prints the layers. **None of these corrections has
  been read in CI yet.**
  Checkpoint C (library and placing) was approved by the owner on 2026-12-14.
  The image viewer is redone ([image-viewer.md](image-viewer.md), [design-system.md](ux/design-system.md#the-picture)):
  floating tools, live sizes, shapes moved by their outline, vertices taken out
  (`Session::move_shape`, `remove_handle`), layers of one line. The annotation editor has the same foot ([dataset-studio.md](dataset-studio.md)):
  `AnnotationTools.svelte`; a handle of the last selection is let go of when something new is
  selected (Delete removed a vertex the new one did not have).
  On the desk machine the browser without a window drew at no even pace on 2026-12-14 (stills of
  seconds with an idle processor, before these changes as well): checks of `bench/shell.mjs` that count on
  time failed there, different ones each run. CI runs them.
  The owner accepted the direction of viewer and annotation on 2026-12-14; **checkpoint D stays
  open** until the application is verified, filmed in CI and looked at. Run 49301648231 on `f109daa`
  failed in four Windows scenarios. Two were faults of the application, corrected: half a step of
  the wheel at 200 %, and a very small picture that could not be enlarged. Two were faults of the
  scenarios (a revision is never given twice; the list of nodes was not open). `inspection` passed
  there and in two runs before, after one failure on `ab89576` **whose cause is still not known**:
  the scenario now says whether a click did nothing, and `recordings.yml` repeats it ten times
  (artifact `repeated`). `e2e/picture.mjs` is new: looking, drawing, changing, painting and going
  from sample to sample in the application at the pace of a hand; it has not run yet.
  [Every interaction](ux/interactions.md) of viewer, annotation and properties is in the catalogue.
  The properties are new ([design-system.md](ux/design-system.md#properties)): `lib/properties`,
  numbers that are pulled, what they do seen meanwhile, several nodes together, expressions in
  colour. Component tests and `bench/properties.mjs`; in the application `engineering.mjs`, to be read.
  The studios have one build ([design-system.md](ux/design-system.md#the-studios)): datasets,
  evaluation, searches, training, Model Manager, calibration by steps, *Timings* on one axis of
  time. Component tests and pages; `calibration.mjs`, `onnx.mjs`, `optimization.mjs` and
  `training.mjs` are still to be read on them.
  Run 49317282972 on `69d39f3`: `inspection` passes, also ten times of ten in *Recordings*
  (49317271963). Red: an example that names the version of the SDK (corrected), two lines of
  status that were cut off in narrow panels and the keys after maximising (faults of the
  application, corrected), and `rasters`, which pointed outside a narrower pane (the scenario).
  **Next:** read the runs on this state and show the films; then debugging, scratchpads,
  comparison and the Project Explorer, problems still open in [known-problems.md](ux/known-problems.md). [Report of the first review](m9.25-first-review.md),
  [270 criteria](m9.25-acceptance-review.md), [audit](ux/audit.md), [concepts](ux/concepts.md).
- Specification of M5: [specifications/m5-vision-studio.md](specifications/m5-vision-studio.md);
  status per criterion in the roadmap's Milestone 5 table.
- **M5.0 (closing M4).** A read-only test interface
  (`window.__openvisionTest`, `viewer/probe.ts`; debug builds started with
  `OV_E2E_DEVTOOLS_PORT` only) reports each viewer's transform, handles,
  mode and readiness. `roi-editing.mjs` and `spatial.mjs` drag handles with
  real mouse input in the built application on windows-latest; M4 rows
  29–32 and 55 are done with that evidence (CI run 48298545560 on
  `e4e1a5b`).
- **M5.1 (viewer).** ADR 0027: Canvas 2D over a tiled raster: an overview
  of ≤1024 pixels, then 512-pixel tiles (`ovimage://…?x=&y=&w=&h=&level=`,
  `encode_region`, OVRG) of the visible area, LRU cache 256 MiB; exact
  readout from level-0 tiles; keyboard navigation; device-pixel-ratio
  handling. `large-image.mjs` (6000×4000) verifies it in the built app.
  `viewer_bench` figures in benchmark-results.md. Doc: image-viewer.md.
- **Inspection.** Histograms and intensity profiles from source pixels
  (`ov_session::analysis`, session, desktop commands, viewer *Histogram* and
  *Profile tool*, MCP `image_histogram`/`image_profile`), verified against a
  generated image's formula in the built app.
- **Pins and comparison.** `Session::pin_image` (bounded, new handles,
  survives runs), MCP `pin_image`, viewer *Pin*/*Unpin*, a *Compare* pane
  with *Link views* for images of the same geometry. Driven in the built
  app by `compare.mjs`.
- **Graph productivity.** Copy/paste (`Session::copy_nodes`,
  `paste_commands`: ordinary edit commands with fresh ids, applied as one
  batch; Ctrl+C/Ctrl+V on the canvas) and visual node groups (layout
  sidecar `groups`, `set_group`; version 3 only when a group exists; frames
  on the canvas). Notes on the canvas (`CanvasComment`, `set_comment`),
  group colours, align/distribute, fit selection, find node, and one undo
  history for edits and layout steps (ADR 0031; layout version 4 only with
  a note or a coloured group). `e2e/graph-editing.mjs` (sixteenth scenario,
  16 checks, local Windows 11) drives moves with undo/redo, multi-select,
  align, a coloured group, a note, find, copy/paste and the saved layout.
- **Overlay layers.** Layer list in the viewer (visibility, order, colour,
  width, opacity, hide all, global opacity) and click-to-pick
  (`viewer/layers.ts`, `OverlayLayers.svelte`). Presentation state only.
  Layer toggles are driven in the built app by `vision-studio.mjs`.
- **Placed overlays and drawings.** Run overlays of another frame are drawn
  through the run's one placement (`place_overlays`); `std.draw`,
  `std.draw.merge` and composite overlays (ADR 0028) colour and label
  shapes from expressions; `example.ring_check` uses them.
- **Datasets and batches.** `ov_session::{Dataset, OpenDataset, DatasetEdit}`
  (`*.ovdata.json`) and `Session::begin_batch` → `BatchJob::execute`
  (accepted/rejected/invalid/cancelled, agreement with expected);
  `ov dataset`, `ov batch --json`; `examples/fixtured-inspection/parts.ovdata.json`.
  Desktop: the Dataset tab (browse, step with arrows, classify, tag, run
  a batch, cancel) — driven in the built app by `datasets.mjs`; the Tauri commands are
  compiled on Windows, Linux and macOS CI. See docs/datasets.md.
- **Recomputation.** `DocumentState::recompute` (policy from declared
  capabilities, blockers with codes), `inputs_revision` on documents and
  runs (out-of-date results), obsolete runs refused with `superseded`;
  desktop toolbar switch *on change* (debounced), driven in the built app
  by `compare.mjs`.
- **Debugger.** `ov_engine::DebugControl` in `RunOptions::debug` pauses
  the one real run before/after any node at any depth: breakpoints, pause,
  continue, step over/into/out, run to a node (`run_to`, inspector
  *Run to here*); a pause carries the values of every graph around it
  (`around`); paused images show in the viewer without pinning;
  cancellation ends a pause; paused time is
  excluded from the budget and durations (ADR 0029, docs/debugging.md,
  `crates/ov-engine/tests/debugging.rs`). Session `RunRequest::debug`,
  `Session::pause_view`; Tauri `debug_workflow`, `debug_state`,
  `debug_command`, `set_breakpoints`, `debug_run_to`; desktop inspector breakpoints,
  toolbar controls (Ctrl+F5, F8, F10, F11, Shift+F11), Debug tab. Component
  tests on Linux; `e2e/debugging.mjs` (twelfth scenario) passed with 9
  checks in CI run 48312297247 on `3232bc0`, and with 14 (run to node,
  paused images) locally on Windows 11 after the run-to change.
- **Drawing geometry.** `OverlayDefinition::with_creation(Gesture, …)`,
  `Registry::create_value`, `TypeDefinition::creation`,
  `Session::create_geometry` (through a placement too), Tauri
  `create_geometry`; viewer draw tool (click, drag, clicks) with backend
  previews, one edit per drawing; std geometry and the example annulus
  (ADR 0030). Component tests on Linux; `roi-editing.mjs` draws, undoes
  and redoes a circle with real mouse input (CI run 48313891776 on
  `a3b2722`, 33 checks). MCP `create_geometry` and the gesture in
  `search_catalog`.
- **Functions.** `DocumentState::functions` (`ov_session::function_index`):
  where each subgraph is used at any depth, what it runs, recursion, node
  types; `duplicate_subgraph`; MCP view `functions`; the node library
  shows uses (opening one goes to its graph and selects the node),
  dependencies and a duplicate button. Headless and component tests only.
- CI run 48313891776 on `a3b2722` (drawing): green, all twelve scenarios.
  CI run 48312297247 on `3232bc0` (debugger): green, all twelve scenarios.
  CI run 48309559437 on `00bd64d` (recomputation): green. CI run
  48308538123 on `3ecbe97`: all eleven scenarios passed, `roi-editing.mjs`
  with 29 checks; every scenario gates the build.

- **Demonstration.** `examples/vision-studio` (workflow, dataset with good,
  defective and four invalid samples, test suite) with headless, MCP and
  built-app scenarios (`e2e/vision-studio.mjs`, thirteenth). The application
  opens a dataset given as second argument. `std.image.load` has error codes;
  `dataset_folder` is absolute. Shared-service table in mcp.md; compatibility
  test over every example; MCP `functions` view. `vision-studio.mjs`
  passed with 27 checks in the Desktop (windows-latest) job of CI run
  48321168194 on `692cb1c` and locally on Windows 11; rows 8, 34, 37, 38,
  39 and 48 are done with that evidence.
- **Fixes from the first local Windows session (2026-12-09).** A race in
  the engine test `stepping_over_into_and_out_of_a_subgraph…` (a second
  step could arrive after the run had paused again) failed CI run
  48321168194; the "not paused" checks now run after the run ended. The
  scenario saved before an undo had reached the document; `saved()` waits
  for "Modified" first. The viewer centred at 100 % half a device pixel off
  in a panel of odd size (`centered` snaps when given the ratio), and kept
  a stale readout when the view changed by key or button under a still
  pointer (it now re-reads the pixel under the pointer).
- **Viewer accuracy, HiDPI and layout (increment after b743945).** The
  canvas is sized from the observed device-pixel box (a fractional panel no
  longer gets a rescaled canvas). `OV_E2E_SCALE` (`1` default, `2`,
  `native`) and `page.emulate` in `e2e/cdp.mjs`; a closed DevTools
  connection now fails the scenario instead of hanging it. New scenario
  `e2e/hidpi.mjs` (fourteenth, 106 checks): ratios 1, 2 and native at
  odd and even sizes. Native ratio 2 verified on the 200 % Windows machine.
  Layout: structured fields stack their label (no sideways scroll in the
  Workflow panel), the type picker is capped at the panel width, the
  viewer's status line wraps between items. `layoutProblems` in
  `e2e/viewer.mjs` checks this in `hidpi.mjs` and `vision-studio.mjs`;
  the latter now asserts each shown sample's run input.
- **Geometry editing tools.** `HandleRole` in the SDK (`Overlay::with_role`;
  std geometry and the example annulus); Shift constrains drags by role and
  drawing drags to 45° steps (`viewer/constrain.ts`); a selected handle is
  moved by typed x/y or arrow keys through `move_handle`, one undo step
  each; polygon edge handles insert vertices. `roi-editing.mjs` (44 checks)
  drives it in the built app. ADR 0025 amended.

- **Closing M5 (2026-12-09, after the owner's M6 brief).** Linked views
  through a shared spatial anchor (ADR 0032, `ov_session::relate`); raster
  overlays as handles with colour maps and `std.draw.mask/heatmap/raster/
  render` (ADR 0033, `examples/raster-overlays`); the viewer's temporary
  measurement tools through the calibration query (`measure_image`,
  `image_calibration`); application-defined outcomes in datasets and
  batches (dataset format 2, `openvision.batch` version 2,
  `examples/inspection-outcomes`); raster and desktop performance figures
  (`m5_bench`, `e2e/measure-desktop.mjs`), which led to colour tables for
  rasters. `e2e/rasters.mjs` is the eighteenth scenario. The M6
  specification is saved as specifications/m6-classical-vision.md.

## Next task

**Milestone 9.25** (the product experience) is begun on
`claude/m9.25-product-experience-redesign`: audit, design exploration and prototypes first,
then the owner's review, then the rest. No broad rewrite of the window before that
review; merging M9.25 needs a separate approval.

**Milestone 9** (performance, execution, optimisation) was accepted by the owner on
2026-12-14 with its limits.
[Report](m9-report.md), [state of each criterion](m9-acceptance-review.md),
[what M9.25 starts from](m9.25-handoff.md),
[specification](specifications/m9-performance-execution-engineering-optimization.md).

What M9 added, and where to read on:

- **Engine**: plan as data, threads, results used again, profiles (ADR 0073 to
  0076, [performance.md](performance.md)); recordings and conditions of breakpoints
  (ADR 0078, [debugging.md](debugging.md), [recordings.md](recordings.md));
  `Session::preview` and `fork` (ADR 0079, [experiments.md](experiments.md)).
- **`ov-optimize`**: searches on datasets (ADR 0077,
  [optimization.md](optimization.md)). **`ov-tasks`**: one lifecycle of long work (ADR
  0080, [tasks.md](tasks.md)). **`ov-workbench`**: the one table of operations behind
  `ov profile`, `plan`, `reuse`, `preview`, `experiment`, `record`, `project`,
  the MCP tools `workbench_*` and the window.
- **Contracts** (SDK 0.15): search strategies, reduced previews, comparison of
  resources, files a result depends on, content and size of values, threads.
- **Window**: what did not change is not drawn again
  ([interaction-performance.md](interaction-performance.md)); trying values, the
  *Performance* tab, conditions and watches, searches in the studio. Scenarios
  `engineering.mjs`, `optimization.mjs`, `interaction.mjs` (CI only).
- **Evidence**: [examples/performance](../examples/performance/README.md),
  [examples/optimization](../examples/optimization/README.md).

Not done, and known: the window has never been measured or judged on a desk
computer; nobody but the author has checked M9; steps nobody reads are not removed
and constants are not computed in advance; the engine's own cost per step rose a
little for graphs of very small steps ([report](m9-report.md)).

**Milestone 8.5** is accepted: 119 of 120 criteria, and training on a graphics
card deferred to
[M17 at the latest](specifications/later-milestones.md#17--training-on-a-graphics-card-owed-by-m85)
([acceptance review](m8.5-acceptance-review.md)). What its numbers on the locked
pictures are worth:
[README](../examples/model-training/README.md#what-the-locked-pictures-were-used-for).

Standing limits: no paid or remote compute, no
model weights beyond the two MobileSAM files without asking, no local automation
of the desktop application.

M9.25 has two texts, the [UI/UX specification](specifications/m9.25-ui-ux-product-experience.md)
and its [supplement](specifications/m9.25-integrated-engineering-experience.md).
Rules for the interface that hold already: [ux/README.md](ux/README.md).

What M8.5 added, and where to read on:

- **Contracts** `ov_core::training` (SDK 0.14): training backends, sample
  selectors. `ov-ext-example` has one of each.
- **`crates/ov-train`**: finds and speaks to workers, experiments, models and
  their proof, the choice of samples, remote workers (ADR 0070 to 0072,
  training.md, training-worker.md). `service` is the one table of operations
  behind `ov train`, the MCP tools `train_*` and the desktop.
- **`training/torch`**: the optional PyTorch worker, twelve architectures. Its
  environment is installed by `ov train setup openvision.torch --yes` from
  `uv.lock` and belongs to the folder, not to the system.
- **`ov-data`**: `training.rs` (contracts, trust in proposals, unmarked
  pictures), `numbered.rs` (a number is given once).
- **`ov-ai`**: `ai.detect.rotated`; `drop_empty` of `ai.segment.instances`.
- **Desktop**: `src/lib/train`, scenario `e2e/training.mjs` (CI only).
- **Examples**: `examples/model-training`, results in `results/`. The pictures
  and models are in `cache/`, which is not committed.

What M8 added, and where to read on:

- **Contract** `ov_core::data` (SDK): samples, annotations, schemas, and what an
  extension adds (formats, checks, analyses, metrics, transformations,
  reports, stores). The example extension uses it.
- **`crates/ov-data`**: storage, versions, import and export, partitions,
  quality, proposals by workflows, training data (ADR 0066, 0067,
  dataset-studio.md).
- **`crates/ov-metrics`**: metrics and statistics as pure functions, checked
  against published results.
- **`crates/ov-eval`**: studies, gates, measurement system analysis, reports
  (ADR 0068, evaluation.md). `service` is the one table of operations behind
  `ov data`, `ov eval`, the MCP tools `data_*` and the desktop.
- **Desktop**: `src/lib/data`, scenario `e2e/dataset-studio.mjs` (CI only).
- **Examples**: `examples/dataset-validation`, on real pictures that are
  fetched, not committed.

For M8.5: `ov_data::training` already writes training data with its contract
(classes, partitions, checksums, what was left out) and never the locked test
partition.

What M7 added, and where to read on:

- **Numerics** (`ov-std` `matrix`, `statistics`; ADR 0062, matrices.md).
- **Mappings** (`ov_core::PlaneMapping`, `std.mapping.*`, `std.image.warp`;
  ADR 0063, mappings.md). SDK 0.12.
- **Calibration and measurement**: `crates/ov-calib`, extension
  `openvision.calibration` (calibration.md, ADR 0065). `openvision.opencv`
  requires it: load it first.
- **Studio**: `crates/ov-calib-studio` (ADR 0064) behind `ov calibration`,
  the MCP tools `calibration_*` and the desktop (`src/lib/studio`).
- **OpenCV**: detectors, `calibrateCamera`, reduce, convolve, Gabor, the
  `photo` module; objdetect and quirc are linked now.
- **Examples**: `examples/calibration` (eight suites, one needs ONNX).

Open:

- No independently measured physical part: physical accuracy is not shown.
  Criteria 93 and 94 are deferred with approval to M12 at the latest
  (physical-validation-protocol.md).
- No UI test was run locally after 2026-12-12: the owner asked for none for
  now. CI still runs every scenario on each push. The last local `pnpm e2e`
  was stopped in `hidpi.mjs` ("timed out waiting for the readout", after 67
  checks passed); the cause is not known, and the same scenario passed in CI.
- A moved camera or lens is only noticed with marks in the picture
  (`calib.calibration.check_marks`). Gauge studies, stereo and hand-eye
  calibration are not part of M7.

**M6.5 closed (2026-12-11).**

- All 100 criteria are reconciled: 3 deferred with approval (67 → M8.5,
  92 → M11, 95 → M8), the rest done (docs/m6.5-acceptance-review.md).
- PR #6 was merged at `fcc1616` and PR #7 at `c5ea3d0`.
- The independent showcase cross-check on 802e2d0 (M6.5 merged into the
  showcase) was identical to a43f8e1.

Done so far:
- M6 merged and its deferrals recorded as approved; the specification with
  the owner's 100 criteria, a proposed design (section 13) and the
  baseline (section 2).
- ONNX Runtime 1.32.0 acquisition (owner's go-ahead 2026-12-11):
  `native/onnxruntime/manifest.json` + `fetch.sh` + `env.sh`, verified on
  Windows x64 (docs/onnxruntime.md). Nothing loads it yet.
- **M6.5-A, typed tensors** (ADR 0046, docs/tensors.md, SDK 0.6.0):
  `ov_core::tensor` (`Value::Tensor`, `core.tensor`, 13 element types,
  typed `Arc<Vec<T>>` host buffers, checked views, opaque `DeviceTensor`,
  axis names, quantisation, image placement with source, `.npy` I/O,
  statistics); `ov_core::tensor_file` (`openvision.tensor` resource
  format, loader `core.tensor.load`); 37 `std.tensor.*` nodes
  (`crates/ov-std/src/tensor.rs`, kernels in `tensor_kernels.rs`);
  `examples/tensors` (suite added to CLAUDE.md and CI); CLI and MCP
  tests; `tensor_bench` in docs/benchmark-results.md. The desktop shows a
  one-line tensor summary (`formatTensor`); no desktop scenario yet.
- **M6.5-B, backend SDK** (ADR 0047, docs/inference.md, SDK 0.7.0):
  `ov_core::inference` (backend and session traits, `ModelArtifact` with a
  confined companion reader, `ModelSchema` input/output checks, discovery
  contained against panics); registry and `ExecContext::inference_backends`
  (the engine passes the plan's set on, as with overlays); new crate
  `ov-ai` (`openvision.ai`: `ai.model.load`, `ai.model.inspect`,
  `ai.tensor_map.*`, `ai.infer` with a 4-session cache per node, no device
  fallback); `example.reference` backend in the example extension (not a
  neural network); `ov backends`, `Catalog::backends`, MCP kind
  `backends`; `examples/inference` (suite in CLAUDE.md and CI).
- **M6.5-C, ONNX Runtime** (ADR 0048, docs/onnxruntime.md): crate `ov-onnx`
  (`openvision.onnx`), `ort` =2.0.0-rc.15 with `load-dynamic` behind the
  `runtime` feature (`--features onnx` on the applications); the library
  from `OV_ONNXRUNTIME`, `ORT_DYLIB_PATH` or beside the executable; CPU
  execution provider; external data read by OpenVision and handed over in
  memory; cancellation through `RunOptions::terminate`; a dependency-free
  protobuf reader and writer (`proto.rs`) and deterministic test models
  (`fixtures.rs`, `examples/make_fixtures.rs`); `examples/onnx-inference`;
  CI job `ONNX Runtime` on three platforms.
- **M6.5-D, model resources** (ADR 0049, SDK 0.8.0): `ov_core::checksum`
  (SHA-256), `ModelSchema::external_files`; `openvision.model`
  (`*.ovmodel.json`) registered by `openvision.ai` with `ai.model.describe`,
  `ai.model.open` (verified, held in memory, pinned by version and SHA-256)
  and `ai.model.info`; `model-schema-changed` in `ai.infer`; the agent tool
  `openvision.ai.model_function` (typed function as `EditCommand`s); `ov
  tool`; `examples/inference/import_model` and `use_model` with a committed
  resource.
- **M6.5-E, pre- and postprocessing** (ADR 0050): `std.image.letterbox`,
  `pad`, `center_crop` composing the image placement; `ai.boxes.convert`,
  `ai.nms`, `ai.boxes.to_frame`, `ai.points.to_frame`, `ai.grid.to_image`;
  spatial tests (`crates/ov-ai/tests/spatial.rs`); `examples/preprocessing`.
- **M6.5-F, classification and detection** (ADR 0051): `ai.classify`,
  `ai.detect`, `ai.class_score`, `ai.detection`, activations and score
  kinds; constructed ONNX models (`brightness_classifier`, `window_detector`
  in `ov_onnx::fixtures`, not trained) with `classify_brightness` and
  `detect_parts` examples.
- **M6.5-G, segmentation** (ADR 0052): `ai.segment.semantic`,
  `ai.segment.prototypes`, `ai.segment.instances`, `ai.instances.flatten`,
  `ai.instance`; a constructed segmenter (`brightness_segmenter`) and the
  `segment_parts` example through the M6 blob tools.
- **M6.5-H, anomaly detection** (ADR 0053): `ai.anomaly.standard_score`,
  `ai.anomaly.decode`; a constructed feature extractor (`cell_means`),
  reference statistics as tensor resources (`train_anomaly`), and
  `inspect_anomalies`.
- **M6.5-I, keypoints, embeddings, OCR** (ADR 0054): `ai.keypoints.decode`,
  `ai.embedding.*`, `ai.ocr.ctc_decode`; a constructed heatmap model
  (`keypoint_heatmaps`) with `locate_marks` (pose from two keypoints) and
  `match_parts` (nearest labelled embedding). OCR is checked only on
  hand-made scores.
- **M6.5-J, devices, precision, remote** (ADR 0055, SDK 0.9.0): device
  policies and observable fallback in `ai.infer`; `compare_precision`
  (f32 vs 8-bit activations); the remote contract
  (`ov_core::inference::remote`) over a loopback in the example
  extension. No accelerator verified (CPU-only runtime package).
- **M6.5-K, seeing AI results** (ADR 0056): overlays for `ai.detection`,
  `ai.instance` and `ai.keypoint`; `Tensor::window` (leading axes by
  index, statistics, ≤ 4096 elements) behind `Session::tensor_window`,
  the desktop's "Elements" toggle, MCP `inspect_tensor` (also over stdio)
  and `ov tensor`; e2e `inference.mjs`. Rows 83–87 and 89–91 partial:
  no desktop model manager, no dedicated result inspectors, histograms
  or feature maps, no dataset work for inference (row 88).

- **M6.5-L, hybrid demonstrations** (`examples/hybrid-ai`, README):
  A, a detector localises plates and one subgraph per detection measures
  them with Find Rectangle, a fixture and Find Circle (checked per plate
  against the generator in `crates/ov-cli/tests/hybrid.rs`, batch over
  `carriers.ovdata.json`); B, a segmenter's mask measured by the M6 blob
  tools and OpenCV contours in one workflow (`--features opencv,onnx`,
  local only: no CI job builds both). Rows 5–7, 93 and 94 done headless.

- **M6.5-M, benchmarks and acceptance**: `examples/onnx-inference/benchmark.mjs`
  and its tables in docs/benchmark-results.md ("Inference (M6.5-M)",
  Windows, constructed models); the measurements made
  `ai.segment.semantic` 5–6× faster (contiguous buffers read directly).
  docs/inference-accuracy.md (row 96); a diagnostic-level equality test
  on the hybrid workflow; docs/m6.5-acceptance-review.md with 18 proposed
  deferrals.

Next, in order:
1. The owner decides the 18 proposed deferrals of
   docs/m6.5-acceptance-review.md and whether to merge PR #6 (needs
   explicit approval).
2. Then M7 (calibration) per the roadmap, or the M6.5 follow-ups the
   owner keeps (desktop model manager, result inspectors, an ONNX e2e
   scenario, a decoder node in the example extension).

Unresolved for M6.5: GlobalAveragePool gives a wrong mean on macOS arm64
with ONNX Runtime 1.32.0 (found in CI; ReduceMean is right). The
classifier example now uses ReduceMean; see `docs/onnxruntime.md`, known
issues; CI run 48767695066 on bd3422e confirmed the macOS ONNX job green. Also: `ort` is still a release candidate (built against
API 24, loads 1.32.0 fine); it cannot report the exact ONNX Runtime
version without `unsafe`, so the backend reports "≥ 1.24" and the build
commit. No Python on the development machine: ONNX test graphs are
written by `ov_onnx::fixtures`; trained task models need another source
(M6.5-F to I).

### Milestone 6 (merged): record of the work

- **M6-A.** OpenCV strategy (ADR 0034: `opencv` crate 0.102, OpenCV
  4.14.0 from a pinned vcpkg manifest, optional `native`/`opencv`
  features); `ov-opencv` always loaded; Canny; `examples/opencv-edges`
  through CLI, MCP and desktop. Missing extensions and capabilities
  (ADR 0035, workflow format 5 with `requires`): structured diagnostics
  (`capability-unavailable`, `extension-missing`), placeholders in the
  desktop, nodes saved unchanged; generic (the example extension declares
  an unavailable `example-accelerator`). `e2e/opencv.mjs` runs in both
  builds (`OV_E2E_EXPECT`). Packaging and runtime dependencies:
  docs/native-dependencies.md (dumpbin results).
- **M6-B.** Formats `gray16` and `gray32s` (ADR 0036,
  docs/image-interoperability.md); `ov_opencv::interop` (`lend`,
  `lend_pointwise`, `image_from_mat`), measured by `interop_bench`.
- **M6-C.** Inventory (`examples/inventory.rs`,
  `inventory/opencv-4.14.0.json`), generator (`tools/codegen.rs`,
  ADR 0037, docs/opencv-node-generation.md), SDK `advanced` and `range`
  inputs (engine code `value-out-of-range`, inspector "Advanced"
  section), 12 generated nodes (filters, thresholds, morphology, Sobel,
  Laplacian, histogram equalisation) with generated tests,
  docs/opencv-coverage.md (generated).
- **CI.** OpenCV jobs on Windows (LLVM 23.1.7 archive checked by SHA-256,
  OpenCV build cached; e2e in both builds), Linux and macOS (vcpkg static,
  tests, example, `ldd`/`otool -L`, desktop compiled, no graphical run).
  CI run 48512470659 on `e34b72a`: every OpenCV job green on ubuntu,
  macos and windows (libclang discovery and the native cache verified).
  Later pushes have not been checked here (never wait on CI): read the
  latest run on the branch first.
- **M6-D (complete for the listed families, still partial overall).**
  Generated arithmetic, colour, filters, Otsu, triangle threshold,
  Scharr, gradient magnitude/direction, mean/stddev, norm,
  multiply/divide/transpose, resize, rotate and pyramids. Custom adapters:
  - DFT/inverse DFT, spectrum magnitude and frequency filter (two gray32f
    fields in frame `frequency`; complex data never becomes 8-bit);
  - split/merge;
  - HSV/HLS/Lab/YCrCb (gray32f fields);
  - affine and perspective warps;
  - `std.affine2d`/`std.homography` in Rust (docs/projective.md).
  Rows 20–26 stay partial for operations not yet covered.
- **M6-E.** ADR 0038 and docs/segmentation.md:
  - label images, `std.blob`/`std.contour`, Blob Analysis, OpenCV
    connected components and 13 contour nodes;
  - `std.segment.markers`; watershed, flood fill and GrabCut (seeded and
    deterministic, iterations with cancellation, pixel limit), convexity
    defects (`src/regions.rs`, `tests/regions.rs`);
  - the `multi-component` example and `e2e/segmentation.mjs`.
  Results draw through the shared raster and blob overlays, with
  placement kept (tested).
- **Compact geometry** investigated (`ov-cli/examples/geometry_bench.rs`):
  about 285 against 16 bytes per vertex, 100–300× packed time. ADR 0039
  deferred it to M9 because it changes the public `ListValue` API (done there).
- **M6-F (first parts).** calib3d, features2d, flann and video are now
  bound and linked (env.sh; inventory regenerated; the coverage report
  lists classes).
  - **Features (ADR 0040, docs/features.md):** `std.keypoint`,
    `std.descriptors` (meaning plus an image matrix), `std.feature_match`
    and `std.registration`. Rust: `std.features.match` (exact; ratio,
    cross-check, kNN, limit) and `estimate_transform` (seeded RANSAC to
    homography). OpenCV: ORB, SIFT, AKAZE, BRISK, FAST, GFTT corners,
    phase correlation and ECC, all tested against ground truth.
  - **Patterns (ADR 0041, docs/pattern-matching.md):**
    `std.pattern.train` makes a `std.pattern_model` (checksum, model
    frame). `opencv.imgproc.find_pattern` searches a bounded angle/scale
    grid with masked NCC, NMS and subpixel refinement. Its pose builds a
    fixture.
  - **Pyramid search:** coarse to fine; input `levels`, -1 automatic and
    0 exhaustive. The canvas keeps the origin's subpixel phase across
    poses. Measured in `examples/pattern_bench.rs` (release, Windows):
    - 73 ms against 1 626 ms exhaustive at the example size;
    - 4K narrow search: 99 ms;
    - 4K full turn: 3.8 s (652 ms with 3 levels).
    Recorded in docs/benchmark-results.md.
  - **Model files:** `*.ovpattern.json` with a template and mask PNG and a
    checksum. `ov pattern save` writes them; `std.pattern.load` reads
    them (codes pattern-not-found, invalid-pattern-file,
    checksum-mismatch).
  - **FLANN:** `opencv.flann.match` (KD-tree for float descriptors, LSH
    for binary ones). It is deterministic through its `seed` and finds
    the same 400 of 400 partners as exact matching.
  - **Geometric matcher (row 38):** OpenCV's generalized Hough (Guil) was
    evaluated (`examples/geometric_eval.rs`) and not adopted:
    - quantised to 3°;
    - nothing found under occlusion;
    - a distractor taken in clutter.
    It is excluded in coverage.json.
  - **Edge matcher (row 38 done):** `std.pattern.find_shape` in ov-std
    (no OpenCV): gradient-direction features, Same/Any polarity, coarse to
    fine with its coarse level on std threads (deterministic join),
    least-squares subpixel fit, evidence and an outcome; Pose only for one
    clear match; `std.pattern.assess` gives the same for any matcher's list.
    Example `edge_localization` (11 cases, CI). Evaluated with
    `examples/matcher_eval.rs` (16 conditions × 8 random poses, three
    sizes): docs/pattern-matching.md. Known limit: heavy occlusion of the
    part's distinctive end (NCC better there).
  - **Industrial localisation example**
    (`examples/industrial-localization`, ground truth in its README):
    - 10-case suite;
    - CLI and MCP tests;
    - desktop scenario `apps/desktop/e2e/localization.mjs` (not in
      `pnpm e2e`; needs a build with OpenCV and `ov` with OpenCV),
      37 checks passed on Windows. It covers training, dragging the
      training region, retraining, saving the workflow and the model
      file, localisation equal to `ov run --json`, the match overlay,
      reopening with "Use a saved file", and the cross-view check below.
      CI runs it with `pnpm e2e:opencv` in the Windows OpenCV job (green
      on `d5512c2`, run 48548880767).
  - **Persistent resources (ADR 0042):** a type's extension registers a
    file format (codec, version, suffix, bound, loader node; SDK 0.5.0);
    `ov_engine::export_resource`/`import_resource` do the file work
    (no silent overwrite, atomic renames, bounds, read-back
    verification). `ov resource export|inspect|formats`, MCP
    `export_resource`/`inspect_resource`/`reference_resource`,
    desktop "Save as file" and "Use a saved file". Pattern models and
    the example extension's tolerances use it.
  - **Two views:** a pattern match is a pose with its source; a model
    places its frame in the training image. `relate_images` relates
    images of different acquisitions and frames through such a pose
    (`placed`), or reports `ambiguous-placement` with the candidates
    when matches disagree; `through` (MCP) or the comparison pane's
    *Relate the images through* chooses one.
    `examples/industrial-localization/inspect_matches.ovflow.json` with
    `two_brackets.pgm`.

Next:
- **M6-F rest (all partial, recorded in their rows):**
  - feature-match correspondences across two views (row 32);
  - an automatic level count that considers image size;
  - host-provided models as resources (ADR 0041).
- **M6-G done so far (headless, Windows):** calipers and edge pairs
  (docs/calipers.md, `caliper_eval`), robust fitting (docs/fitting.md),
  Find Line/Circle/Ellipse/Rectangle (`find.rs`). Roadmap rows 41, 42,
  44–50 done (headless).
- **Diagnostic plots (row 43 done, ADR 0043):** `register_plot` in the
  SDK, `Session::output_plot`, desktop `PlotView` linked to the image
  (`plotFocus`), MCP `plot_output`; caliper profiles with every
  candidate's status; the find tools output one profile per caliper; the
  example extension plots its dimension report.
- **M6-G demonstration:** `examples/precision-measurement` (8 cases,
  ground truth, CLI suite in CI, MCP test, desktop scenario
  `e2e/measurement.mjs`, 21 checks on Windows with the profile plots).
- **Hole-diameter bias fixed:** radial calipers bend to the expected
  outline (docs/fitting.md "Diameter bias", `examples/circle_bias.rs`);
  the example's holes now within 0.01 px.
- **Compact-geometry gate done:** `geometry_gate` met ADR 0039's trigger;
  packed `ListValue` storage implemented (ADR 0039 amendment). Profiles of
  the find tools (≈30 % of precision-measurement runs) wait for
  diagnostic levels (M6-H item 14).
- **Find-tool cases verified** (docs/fitting.md table, 7 new tests). Open:
  no plausibility check of a find result against the expected shape.
- **M6-H golden-image comparison done:** `std.inspect.golden`
  (docs/inspection-tools.md).
- **Surface, gaps, bead done:** `std.inspect.surface`, `gaps`, `bead`
  (docs/inspection-tools.md); caliper pair rules shared (`choose_pair`,
  `probe_pair`).
- **Presence and code reading done:** `std.inspect.presence`; extension
  `openvision.codes` (`crates/ov-codes`, rxing; ADR 0044,
  docs/code-reading.md), loaded by CLI, MCP and desktop.
- **Diagnostic levels done** (ADR 0045); inspector tags diagnostic
  outputs.
- **Industrial demonstration done:** `examples/industrial-inspection`
  (12 images, 13 cases, dataset, in CI; uses `ov-codes`, the extension
  proof of row 60), `inspection_bench` at three sizes (benchmark-results.md).
- **M6-I review:** [m6-acceptance-review.md](m6-acceptance-review.md):
  status of the 80 criteria (done, done headless or synthetic, partial with
  what each lacks), OpenCV coverage counts, final verification. Desktop
  scenario `e2e/inspection.mjs` for the demonstration (in `pnpm e2e` and
  CI).
- **M6-I final acceptance (2026-12-10):** diagnostic outputs that are read
  are always filled (ADR 0045 amendment, `omitted_diagnostics`); surface
  inspection and code reading restricted to their regions (4K run 474 →
  210 ms, 294 → 74 MiB); new OpenCV nodes (border, DCT, Luv/XYZ/YUV,
  min/max locations, channel statistics, threshold in a mask, LUT, white
  balance, colour distance); MCP tests from an empty document, by features
  and a fixture from a registration; zone raster in `e2e/inspection.mjs`;
  `features_bench`. M6.5 renamed "Deep Learning and AI Inference" with its
  direction in product-vision.md and later-milestones.md (not started).
  Review: 55 done, 10 done headless, 2 done synthetic, 13 partial with a
  deferral proposal each — they need the owner's approval
  (m6-acceptance-review.md, "The partial criteria").
- **Final verification (2026-12-10, Windows):** workspace 754, OpenCV
  547 (ov-opencv 323), frontend 297, all 21 e2e scenarios (578 checks),
  both OpenCV scenarios (44), every suite; CI green on `d4bfcbe`; the run
  on the final head is in PR #5. Known issue: one `components.mjs` start-up
  timeout on a CI runner (6ac2f69), not reproduced.
- **Next:** the owner's milestone review of PR #5 and a decision on the
  13 proposed deferrals. M6.5 is not started.
- **Known limit:** the pattern angle refinement is weaker when the scale
  is searched too (1.36° on a 2° grid).

Native toolchain on the development machine (installed 2026-12-10 with the
owner's approval): LLVM 23.1.7, CMake 4.4.4, vcpkg at `C:/Users/birli/vcpkg`
(baseline c36b16e), OpenCV installed to
`C:/Users/birli/vcpkg/installed-openvision`. Builds with OpenCV: `. native/opencv/env.sh` first (docs/opencv.md).

Smaller M5 gaps recorded in their rows, not criteria of their own:
removing a polygon vertex in the image (19), layer purposes and presets
(12–14), importing a function from another workflow (44), ROI
synchronisation across panes (9, optional), a calibrated measurement driven
in the built app (24, covered headless and in vitest), GPU compositing and a
release build of the application not measured (53), macOS untested in use
(54).

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` run on Windows CI only. Rows verified only on Linux say so.

Windows 11 development machine (2026-12-09): everything, including
`--workspace`, the six example suites and all e2e scenarios (14 since `hidpi.mjs`), passed
locally at each pushed commit of 2026-12-09.

## Unresolved issues

- **macOS:** resolved 2026-12-11. CI run 48874021806 runs ONNX Runtime
  1.30.1 on macOS arm64; the pooling self-check passes, and the tests and
  suites pass. docs/onnxruntime.md and `package.mjs` said otherwise and
  were corrected. No macOS package exists (it is neither implemented nor
  verified), and Intel Macs are not covered.
- Counts in outcome batches: `counts.accepted`/`rejected` are verdict
  counts and stay 0 by outcome (documented, showcase D6 follow-up).
- Area semantics (ADR 0061), resolved at the M6.5 acceptance:
  - `contour_area`, `perimeter` and `circularity` are defined on the walk
    through boundary pixel centres, and are correct in every case tested;
  - their descriptions now say so;
  - docs/segmentation.md, "Area quantities", separates the six areas.

  A cell-boundary area and calibrated areas are planned for M7.

- No person has reviewed the screenshots of the e2e scenarios (CI artifact
  `e2e-screenshots`): artifact downloads are blocked by the container's
  network policy. image-viewer.md describes how to review the viewer by eye.
  Rendering checks so far are automatic (canvas pixels).
- E2E practice (user's request, 2026-12-09): run only the scenarios a change
  touches; the full `pnpm e2e` once before the final milestone review.
- `hidpi.mjs` readout steps were flaky (a pointer move to the position the
  pointer already had fires no event); fixed by arriving from nearby, 3/3
  since. `vision-studio.mjs` now waits for each layer toggle to apply.
- Native HiDPI is verified on one Windows machine (ratio 2); CI runners
  report their own ratio (likely 1).
- Twice in about eight local runs the DevTools connection closed in the
  middle of a scenario (code 1006): once in `hidpi.mjs` (then a hang, now
  an error), once in `roi-editing.mjs` during a full `pnpm e2e`; both passed
  on rerun (roi-editing five times alone). Cause unknown; `roi-editing.mjs`
  now reports whether the application was still running.
- Screenshots 70–76 and 80–81 were looked at by Claude on the Windows
  machine (not by a person). The two layout faults seen in 70–76 are fixed.
- macOS is untested; the Tauri shell does not build in the Linux container.
- OpenCV region-of-interest views leak row padding into neighbourhood
  operations (found by generated tests, 2026-12-10): `lend` copies padded
  rows; `lend_pointwise` keeps the view only for pointwise operations.
- The OpenCV inventory covers the bound modules (core, imgproc) only.
- Point lists built by std are packed (ADR 0039 amendment); OpenCV
  adapters and literals still build items.
- Found by the new scenarios and fixed (2026-12-09): automatic
  recomputation never turned on in the desktop (`host-resources` blocked
  every workflow; removed, see editing-session.md); `foreground-ratio.mjs`
  expected format version 3 after the bump to 4 (CI runs 48380869305 and
  48383934476 failed there; it now reads the version from the example).
- CI run 48370443775 on `8cbc780`: `roi-editing.mjs` timed out waiting for
  the five nodes (0 checks) — a start-up flake; the next run passed.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
- `compare.mjs` timed out in CI waiting for the main pane to zoom while two
  panes are linked (runs 48414602234 on `db8ed9e`, 48417228286 on
  `a457174`, 48421753652 on `dd1935a`; windows-latest). The added
  diagnostics showed the cause: the pane's canvas was topmost at the
  point and received no wheel event, three times in a row, also higher in
  the pane, while moves and clicks there arrive. The runner's real window
  is smaller than the emulated 1440×900 page and the browser drops wheel
  events outside it. When no wheel arrives, the scenario now zooms with the
  pane's *Zoom in* button and says so; locally the wheel is used. In run
  48427284593 on `e144da9` that button did not zoom either: most likely its
  click also fell outside the real window (the narrow pane's controls sit at
  x ≈ 1080–1440; nothing showed input arriving there). Unproven: if it
  recurs, read the view log the probe now keeps (`viewLog`, printed on
  failure); fitting the emulated viewport to the real window would remove
  the cause. Green on `baa16ca` (run 48428963440).
  `cancel-and-conflict.mjs` once timed
  out at start waiting 10 s for the first node (same run); it now waits
  30 s like `compare.mjs`.
