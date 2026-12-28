# OpenVision Studio — the desktop application

Status: **implemented** as the first usable editor (roadmap criteria 20–27).
What it cannot do yet is listed under [Limitations](#limitations).

## Running it

Prerequisites: Rust, Node.js ≥ 22, pnpm, and the
[Tauri 2 platform prerequisites](https://tauri.app/start/prerequisites/)
(on Windows: the WebView2 runtime, present on Windows 10/11).

```sh
cd apps/desktop
pnpm install --frozen-lockfile

pnpm tauri dev                       # development, with hot reload
pnpm tauri build --debug --no-bundle # a binary in target/debug/
pnpm tauri build                     # release build and installer

# open a workflow at start-up
../../target/debug/openvision-studio ../../examples/foreground-ratio/foreground_ratio.ovflow.json
# a workflow and a dataset, shown in the Dataset tab
../../target/debug/openvision-studio ../../examples/vision-studio/part_check.ovflow.json \
    ../../examples/vision-studio/parts.ovdata.json
```

Checks, all run from `apps/desktop`:

```sh
pnpm check   # TypeScript and Svelte diagnostics
pnpm test    # unit and component tests (Vitest)
pnpm build   # production bundle
pnpm e2e     # drives the built application (Windows; see testing.md)
```

## Structure

```
apps/desktop/
  src-tauri/            Rust: the Tauri shell (crate `ov-desktop`)
    src/lib.rs          commands, image scheme, extension registry
    capabilities/       what the web view may ask the shell to do
  src/                  TypeScript + Svelte 5
    lib/bindings/       GENERATED from Rust types — do not edit
    lib/backend/        the boundary: Backend interface, Tauri implementation
    lib/state/          AppModel: reactive mirror of backend state
    lib/graph/          projection of a document to nodes/edges, canvas
    lib/panels/         toolbar, library, explorer, inspector, bottom panel, viewer
    lib/editors/        value editors for the core scalar types
    lib/extensibility/  registries for optional custom UI
    lib/components/ui/  shadcn-svelte components (button, input, resizable)
    test/fixtures/      GENERATED from the real backend — do not edit
  e2e/                  end-to-end test of the built application
```

### Who owns what

| Concern | Owner |
| --- | --- |
| The workflow, its validity, undo history, dirtiness | `ov-session` (Rust) |
| Node definitions, types, what can connect to what | registry / `ov-engine` |
| Execution, results, timings | `ov-engine` |
| Node positions, viewport, collapsed state, run inputs | `ov-session` layout, stored in the sidecar |
| Selection, open tab, theme, image zoom | frontend only, not persisted |

The frontend sends a command and replaces its copy of the document with the
snapshot that comes back. `projectGraph` (`lib/graph/projection.ts`) is a pure
function from that snapshot, the catalog and the last run to what the canvas
draws. Svelte Flow holds only transient interaction state (a drag in
progress); an edge appears when the backend's snapshot contains the
connection, not when the user releases the mouse.

Changes of the document are sent one at a time, each with the revision the
window shows. If the session is at another revision — something else
changed the document — the edit is refused, the window loads the current
document and shows the reason ([transactions.md](transactions.md)).

### The shell

`ov-desktop` is an adapter. Each command locks the session, calls one method
and returns its result:

`get_catalog`, `get_document`, `new_document`, `open_document`,
`save_document` (with `overwrite` for the person's explicit decision),
`disk_status`, `reload_document`, `apply_edit`, `apply_edits` (several
commands as one change), `apply_edits_moving`, `insertion_offer`, `followers`, `undo`, `redo`, `update_layout`, `run_workflow`,
`run_progress`, `cancel_run`, `get_last_run`.

- Every command runs on a worker thread, never on the UI thread.
- `run_workflow` holds the session lock only to prepare and to store the run;
  the execution itself happens without it, so the interface stays responsive
  and `cancel_run` can be served.
- Errors are returned as `ErrorView` (`kind`, `message`, `diagnostics`).
- The shell is the composition root: `build_registry` is the one place that
  names extensions (`ov-std` and the example extension).

### Permissions

The web view's capability (`capabilities/default.json`) grants
`core:default` and three dialog permissions (`open`, `save`, `ask`). There is
no file-system, shell, HTTP or process permission: files are read and written
by Rust code behind explicit commands. The content security policy allows
scripts from the application itself only, and connections only to Tauri's
IPC and to the `ovimage` scheme.

## Rendering nodes from backend data

There is no code for any particular node in the frontend. A node on the
canvas, its row in the library and its form in the inspector are all produced
from its `NodeDefinition` in the catalog:

- title, description, category, extension → header, library entry, inspector
- inputs and outputs with their types → ports, coloured by a hash of the
  type id (so extension-defined types get a colour too; a list or optional
  takes the colour of its element)
- type parameters of a generic node → a section in the inspector showing
  what the backend resolved each one to, with a type picker to choose it
  explicitly or leave it to inference
- defaults → shown on unbound ports; starting value of a new constant
- `advanced` inputs → folded into an "Advanced" section of the inspector,
  opened by itself when one of them is bound or has an error
- `range` of a number input → the constant field keeps to it while it is pulled,
  refuses values outside it and says so (the backend checks constants again:
  `value-out-of-range`)
- capabilities → words (`stateful`, `non-deterministic`, `side effects`)

The form itself is `lib/properties` (`PropertyRow`, `OutputRow`, `ManyNodes`);
how it behaves is in [ux/design-system.md](ux/design-system.md#properties). A
value editor an extension registers may tell `onlive` what it shows while it
changes; the value is then in the hand like a number that is pulled.

The example extension's `example.image.invert` appears and works without the
frontend knowing it exists. `projection.test.ts` goes further and renders a
node type invented inside the test, from a definition alone.

A node whose type is not registered (an extension or a capability is
missing) is drawn as a placeholder: the inputs its bindings mention, the
outputs other nodes and published outputs read from it, its constants and
connections, and the diagnostic's own words. The inspector says what it
needs (`missing`: the extension, or the capability and why it is
unavailable) and that the node is kept and saved as it is.

### Variables

The workflow panel lists the workflow's variables ([variables.md](variables.md))
and edits them with `set_variable` / `remove_variable`: display name, scope,
type, and — by scope — the value, the default with a separate "Run with"
value (stored in the layout, sent with `set_run_variable`), or the source of
an execution variable chosen from every node output, workflow input and
other variable. Diagnostics located at a variable are shown in its row and
in the Problems tab.

In the inspector an input's source can be set to "Variable"; every declared
variable is offered with its type and the backend decides whether it fits.
On the canvas the port shows the variable's display name. The binding stores
the identifier, so renaming a variable changes what is displayed and nothing
else.

### Expressions

An input's source can be set to "Expression" in the inspector, and an
execution variable's source to "expression…" in the workflow panel. Both open
the same multiline editor (`ExpressionEditor.svelte`):

- The draft starts from an expression that reads what the port read before
  (a variable becomes `name`, a workflow input `@name`, a connection
  `$node.port`, a scalar constant its literal). Nothing is stored until
  **Apply** (Ctrl+Enter); Escape or Revert discards the draft.
- While typing, the draft is sent to the backend (`check_expression`,
  debounced). The editor shows the inferred type, the type the place expects,
  every problem with `line:column` — clicking one selects the affected text —
  and what the expression reads.
- Completion offers the variables, workflow inputs, node outputs and
  registered functions (with their signatures) that contain the word being
  typed; Tab or a click inserts one. Names that need backquotes are inserted
  with them.
- On the canvas the port shows `ƒ` and the text.

The frontend contains no parser and no typing rules for the language. What
it knows is how names are spelled (`src/lib/expression.ts`): when a name
needs backquotes and which sigil a workflow input or node output takes.

### Groups

With nodes selected, the canvas offers a label field and **Group**: the
selection is framed as a labelled group (`set_group`, layout only — no
revision, the workflow file unchanged, one undo step). The frame is drawn
behind the nodes and follows them while they are dragged; clicking its label
selects its nodes, the dot changes its colour, × removes the group and
leaves the nodes where they are. A node may belong to several groups.

### Notes, arranging and finding

- **Note** (top right of the canvas) adds a note in the middle of the view
  (`set_comment`, layout only). It is drawn over the nodes, dragged by its
  bar, edited in place (saved when the text field loses the focus),
  recoloured with the dot and removed with ×.
- With nodes selected, **Fit** shows them; with two or more, the buttons
  next to it align left edges, top edges or centres, and (three or more)
  distribute them with equal gaps (`src/lib/graph/arrange.ts`). Each is one
  `move_nodes`.
- **Find node** selects the first node whose id or title contains the text
  and shows it; Enter goes to the next match.
- Ctrl+Z / Ctrl+Y undo and redo moves, collapsing, groups and notes in the
  same history as edits ([ADR 0031](adr/0031-layout-undo-and-canvas-notes.md)).
- Ctrl+click adds a node to the selection; Shift+drag selects a rectangle.

### Copy and paste

Ctrl+C copies the selected nodes of the graph that is shown
(`Session::copy_nodes`); Ctrl+V pastes them into the graph that is shown,
which may be another subgraph or another document. Neither key acts inside a
text field, and Ctrl+C leaves selected page text to the system. The window
keeps the copied nodes itself — the system clipboard is not used yet. The
backend prepares the paste (`Session::paste_commands`) and the window applies
its commands as one batch: one revision, one undo step. Each further paste
of the same nodes lands 40 px further away; the pasted nodes are selected.

### Editors and inspectors from type definitions

The frontend never decides what a type is. The catalog carries every
`TypeDefinition`; the document snapshot carries the concrete types the
compiler resolved for every port (`DocumentState.node_types`). From those:

- `lib/editors/ValueField.svelte` edits a constant of any type by the *kind*
  its definition declares: scalar → text field or checkbox; enum → a selector
  listing the declared variants by label; optional → a presence toggle around
  the inner editor; list → one row per item with add/remove; struct → one row
  per field. The editors nest, so `List<Optional<acme.tolerance>>` works
  without further code. A stored enum variant the type no longer has stays
  visible and is marked. A type with no constant form (an image, an opaque
  extension value) is shown read-only and "Constant" is not offered for it.
- `lib/inspectors/ValueView.svelte` displays a run-time value the same way,
  read-only: enum label, `none`, collapsible lists (the backend sends at
  most 64 items and the total length) and structures, image metadata, and
  the named parts an opaque value exposes. It is used in the inspector and
  the Results table.
- `lib/editors/TypePicker.svelte` chooses a type from the registered ones,
  including the arguments of a constructor (`List<…>`).
- `lib/types.ts` holds the presentation helpers (names, colours, initial
  constants). Compatibility and inference are not reimplemented there.

`editors.test.ts` renders all of these for the standard library's enum, the
example extension's enum and for definitions invented inside the test.

### Feedback while connecting

When a connection is dragged from a port, the editor asks the backend which
ports it may end at (`connection_candidates`). The backend tries each one
with the compiler on a copy of the workflow, so implicit conversions, generic
inference, capability constraints and cycles are judged exactly as validation
judges them. In a graph whose nodes depend on each other through connections
only, cycles are read from the connections once and pairs alike in everything
the verdict depends on are compiled once (`ov_session::candidates`; tests
compare the answer with trying every pair): 1000 nodes take about 20 ms instead
of 8 s. The window works the answer out on a copy of the workflow, so the
connection sent on letting go never waits behind it. Candidates are outlined,
the others are dimmed and refuse the drop. Until the answer arrives nothing is
ruled out; a port whose source type is still unknown (an unresolved generic
node) is not ruled out either. The connection is validated again when it is
made. `bench/connecting.mjs` drives the canvas at 50, 150, 151, 500 and 1000
nodes (on both sides of the 150 nodes above which only what is in view is
drawn): a new connection, undo, redo, panning its ends out of view and back,
zooming and disconnecting.

### Extension points

`lib/extensibility/registry.ts` defines four registries, keyed by the same
stable identifiers the backend uses:

| Registry | Key | Contribution |
| --- | --- | --- |
| `nodeRenderers` | node type id | replaces the generic node on the canvas |
| `valueEditors` | data type id (the constructor for a parameterized type) | edits a constant of that type, in place of the generic editor, at any nesting depth |
| `typeInspectors` | data type id | shows a run-time value, in place of the generic view |
| `panels` | panel id | an additional panel |

The editors for `core.bool`, `core.int`, `core.float` and `core.string` are
registered through `valueEditors` like any contribution would be
(`builtins.ts`). `nodeRenderers`, `typeInspectors` and bottom-area `panels`
are consulted by the application but nothing registers in them yet.

**Not implemented:** loading contributions at run time from an extension
package. Today a contribution must be compiled into the frontend. The
registries are the contract such a loader would target.

## Image transport

Pixels never travel as JSON or Base64.

1. A run result (`RunView`) contains, for each image output, only
   `ImageInfo { handle, width, height, format }`.
2. The viewer requests the pixels from a custom URI scheme served by the
   shell: `ovimage://localhost/<handle>?max=<pixels>`
   (`http://ovimage.localhost/<handle>` on Windows; `convertFileSrc` picks
   the right form).
3. The shell answers with `application/octet-stream`:

   ```
   offset  size  content
   0       4     magic "OVIM"
   4       4     format version = 1            (u32, little endian)
   8       4     preview width
   12      4     preview height
   16      4     source image width
   20      4     source image height
   24      w·h·4 RGBA8 pixels, rows top to bottom, no padding
   ```

4. The frontend copies the bytes into an `ImageData` and draws it on a
   canvas (`decodePreview` in `lib/backend/preview.ts`).

5. For detail beyond the preview the viewer requests *regions*:
   `ovimage://localhost/<handle>?x=<x>&y=<y>&w=<w>&h=<h>&level=<L>`.
   The answer (`encode_region`, `decodeRegion`) has a 48-byte header of
   little-endian `u32`s — magic `OVRG`, version 1, the region actually
   covered after clipping (x, y, width, height in source pixels), level,
   output width and height, channels, source width and height — followed by
   `out_w · out_h · channels` bytes. Grey is one channel, RGB three, RGBA
   four. Level 0 is the exact source; level L averages each `2^L` square.
   A region starts inside the image, holds at most 4096² output pixels and
   has a level of at most 12; otherwise `400`. How the viewer uses them:
   [image-viewer.md](image-viewer.md).

Details:

- **Preview size.** The viewer asks for `max=1024` (an overview) and
  fetches tiles for detail. If the image's longer edge exceeds `max` (4096 by
  default) it is reduced by an integer factor with nearest-neighbour
  sampling. The header keeps the source size, so the viewer reports pixel
  coordinates in the original image. Smaller images are sent unscaled.
- **Formats.** Gray becomes R=G=B, alpha 255; RGB gets alpha 255; RGBA is
  passed through.
- **Lifetime.** Handles are valid until the next run finishes or another
  document is opened (see [editing-session.md](editing-session.md#images)).
  A stale or unknown handle gets `404`, a malformed one `400`. Handle numbers
  are never reused, so a late request can never show the wrong image.
- **Caching.** Responses are `Cache-Control: no-store`, and the viewer
  discards a response that arrives after the selection has moved on.
- **Memory.** The shell keeps no copy: a response is encoded from the shared
  buffer on a worker thread and dropped after sending. The frontend holds the
  overview of the image on screen and a tile cache bounded by bytes
  (256 MiB). Histograms and profiles are computed by the backend from the
  source image (`image_histogram`, `image_profile` commands) and cross as
  small JSON results: statistics, not pixels.

The same bytes are asserted on both sides: `preview_encoding_matches_…` in
Rust and `decodes the documented byte layout` in TypeScript.

## Overlays and handle editing

The viewer draws overlays (generic primitives from the backend, see
[ADR 0025](adr/0025-overlays-and-handles.md)) on top of the image, in screen
space, never into the pixels: those of the selected node's outputs and of
outputs switched on with **Overlay** in the inspector. Only overlays in the
frame of the shown image are drawn, mapped through its pixel origin (a
crop) and the preview's scale; the status line names the frames it left
out. **Edit in image** on a constant input whose type has handles (any
`editable` type in the catalog), in the inspector, or on the stored value
of such a variable, in the Variables panel, shows its handles in yellow;
dragging one asks the backend for the moved value at each position (one
request in flight) and sends a single `set_binding` (or `set_variable`)
when the button is released, so undo reverts the whole drag. The image list includes images produced inside
subgraph runs (`call/0/load.image`), and inside a subgraph the inspector
shows the outputs of the run the canvas shows.

A shape in another frame is drawn and edited through the fixture the last
run found for it (the status line shows `part→image` and the placement); a
shape in a frame no run placed is named in the status line, not drawn.

Verified by vitest (`spatial.test.ts`, `overlays.test.ts`, `probe.test.ts`)
against fixtures generated by the backend, and in the built application on
Windows by dragging handles with the mouse (`roi-editing.mjs`, `spatial.mjs`;
see [testing.md](testing.md#end-to-end-test-of-the-application)).

## Datasets

The **Dataset** tab of the bottom panel (`panels/DatasetPanel.svelte`,
model `state/datasets.svelte.ts`) opens one dataset beside the document
([datasets.md](datasets.md)). The backend keeps the manifest: every change
(import a folder or chosen files, expected classification, tag, remove) is one
`DatasetEdit`, saved as it is made, with no undo; removing asks first and
never touches the image files.

- **Showing a sample** sets its absolute path as the run input of the
  workflow's `core.string` input (the only one, one whose id contains
  `image`, or the one chosen) with `set_run_input`, and runs the workflow,
  so the viewer, overlays and inspector show that part. Arrow keys (or
  `j`/`k`) and the arrow buttons step through the listed samples; the tab
  stays open while stepping.
- **Filters** by name, tag and expected classification narrow the list;
  a batch runs the listed samples.
- **Run batch** runs the document's workflow over the listed samples on a
  worker (`run_batch`), polls the results so far (`batch_progress`, shown
  as *n of m*) and can be cancelled (`cancel_batch`). The verdict is the
  workflow's only `core.bool` output or the one chosen. Outcomes are a
  column of their own beside the expected classification: accepted,
  rejected, invalid (with the failing node and code) and cancelled, and
  `≠ expected` where the verdict disagrees. A batch never changes an
  expected classification, and its report is not saved.
- Missing files, and files changed since import, are named above the list.
- **Thumbnails** (`SampleThumbnail.svelte`): each row shows a small
  picture of its file, fetched from `ovimage://…/sample/<id>?max=<px>`
  when the row scrolls into view and kept until the file changes; a file
  that cannot be read is marked.

Tested with component tests against the fake backend
(`panels/datasets.test.ts`); the Tauri commands are thin wrappers around
`ov_session::OpenDataset` and `Session::begin_batch`. No end-to-end
scenario drives the panel yet (the native file dialogs cannot be driven).

## Dataset Studio

**Datasets** in the toolbar opens it in place of the workflow
([dataset-studio.md](dataset-studio.md), [evaluation.md](evaluation.md)).
`src/lib/data` shows, `state/data.svelte.ts`, `annotate.svelte.ts` and
`evaluate.svelte.ts` hold what is on screen. It owns no data: every change is
a request of `ov_eval::service` with the revision shown, and what is shown is
the answer. Filters, sorting and numbers are the service's.

- Only the tiles in view exist. Thumbnails come as small PNGs through
  `ovimage://`; at most 600 stay in memory.
- The editor draws geometry from overlays and creates it by the type's
  gesture, so a type of an extension needs no code here. Areas are drawn from
  their runs.
- Long work runs in the backend with its progress and can be cancelled.
- Component tests: `src/lib/data/data.test.ts`. The built application is
  driven by `e2e/dataset-studio.mjs`, in CI.

## Calibration Studio

The **Calibration** button of the toolbar opens the studio
(`src/lib/studio`, model `state/studio.svelte.ts`). It shows one project of
the headless service `ov-calib-studio` ([ADR 0064](adr/0064-calibration-studio-service.md),
[calibration.md](calibration.md)) and keeps no state of its own.

- **Set-up**: the target, the detector, the estimation and the validation.
  The forms are made from the methods of the registry, so an extension's and
  OpenCV's methods appear without frontend code. The camera, lens, focus and
  aperture are recorded.
- **Views**: images with role (estimate or validate), status, features and
  residual. Features are drawn over the picture with arrows for their
  residuals; one can be left out or moved, with a reason. Undo and redo.
- **Results**: residuals of fit and validation, warnings, parameters with
  deviations, plots of residuals and coverage, the corrected picture.
- **Trying it out**: distance, width, angle, circle and area from positions
  clicked in the picture, with uncertainty, its budget and what is not in it,
  and a decision by limits.
- **Files**: save the project, the target and the calibration; approve,
  withdraw and compare calibrations; add one to the open workflow.

A change after the estimation marks the calibration as out of date.

In the ordinary image viewer, **Measure** can measure through a mapping of the
last run (*through*), so that a segment drawn in a raw image is given in
millimetres. Such a measurement is a look, not an inspection.

The inspector shows `calib.*_result` values with status, uncertainty, budget
and missing sources, lists of them as a table linked to the viewer, and a
`calib.decision` with its rule and limits (`lib/inspectors/physical`).

`e2e/calibration.mjs` drives all of this on simulated pictures and compares
the result with the command line.

## What a change did

After a run that followed a change, and while a value is tried, the graph shows where the results
differ from those before (`state/change.svelte.ts`, `graph/marks.ts`):

| State | On the node |
| --- | --- |
| Changed | outline, the word, and both values: *0 → 12*; a picture says *changed*, with the number of pixels in its hint |
| Preview, Approximate | the same with a dashed outline and that word |
| Waiting | values faded, and the word: the change reaches this node and it has not run since (`DocumentState::waiting`) |
| Not run | *not run*, with the reason in its hint |
| The same | nothing |

The line below the graph says the state, what was changed, what that did to the outputs (*no output
changed* where none did) and how long it took. In a narrow window the setting gives way first, then
outputs and time; the hint keeps them. Pressing it lists every output before and after and folds the
equal ones; *Clear marks* takes the marks away without changing the workflow, *All results* opens the
bottom panel. Without a change to tell of, pressing it opens that panel, as before.

**Before.** While `B` is held (*Results before the change*, changeable in *Keys…*), graph, properties
and viewer show the results before the last change, or during a look those of the document. The
viewer has the same as a switch, *Before / Now*, and both beside each other. Nothing runs for it.
A key whose command ends when it is released may be a letter alone.

The marks do not show inside subgraphs: values of subgraph runs are not kept. Opened again, a
workflow has no result before.

## Debugging

Breakpoints are set in the inspector (*Break before / after*) and drawn as
a red dot on the node. *Debug* in the toolbar (Ctrl+F5) runs the workflow
through `debug_workflow`; Shift+click or Ctrl+Shift+F5 pauses before the
first node. While the run waits, the toolbar shows continue (F8), step over
(F10), step into (F11), step out (Shift+F11) and pause, and cancel stops
it. The model polls `debug_state` with the run's progress; the paused node
is outlined, the *Debug* tab lists where the run waits, the frames around
it, the values computed so far and the breakpoints, and the inspector shows
the paused values of the graph on the canvas. An automatic recomputation
does not start during a debug run. Semantics and limits:
[debugging.md](debugging.md).

## Results inside subgraphs

The Timings tab is the trace of the last run as a tree; the canvas of a
subgraph shows the results of one chosen run of it; a failure inside a
subgraph leads to the node that failed. While a run executes the status
bar shows how many nodes and iterations have run. See
[tracing.md](tracing.md#in-the-desktop-application).

## A maximised image viewer (showcase G13)

A button of the viewer, or `F` in it, gives it the whole window, both panes
when two are compared. `Escape` brings the rest back. What lies below stays
as it is: the run, the selection and the layers carry on. It is presentation
only and not written to the layout.

**Planned, not implemented:** a detached second window with a pinned image.
It needs a second webview, events for run and selection, and a decision on
which window owns the keyboard: an ADR before code. Fullscreen would be a flag
of it.

## Limitations

Stated so that nothing here is mistaken for more than it is.

- **Windows only verified in use.** The application is exercised on
  Windows (CI and Windows 11). CI builds it on Linux and macOS too, which
  proves only that it compiles there; see [platforms.md](platforms.md) for
  why there is no automated interaction test on macOS and for a manual
  procedure.
- **Native dialogs are not covered by automation.** Open, Save As and the
  "discard changes?" confirmation use operating-system dialogs, which the
  end-to-end test cannot drive. The logic around them is unit tested with a
  test double.
- **One document, one window.** No tabs, no recent files.
- **No node renaming.** Notes are not attached to nodes and do not move
  with them.
- **Expressions draw no wires.** A node output read by an expression orders
  execution but is not shown as an edge; the editor lists what is read.
  There is no syntax highlighting.
- **The matched type of a `match` and the bounds of loops have no form.**
  The inspector changes the subgraph of every role of a structured
  operation, adds and removes optional roles and cases (*Subgraphs*
  section, driven by `body_choices` from the backend), and edits the
  explicit order (*Runs after*). The type a `match` compares, `attempts` of
  a `try` and the bounds of loops are changed with `replace_node`
  (commands, patches).
- **Patches have no user interface.** They are applied through the session
  API or `ov patch`. A patch written to the open file is noticed when the
  window gets the focus or saves: without unsaved changes the document is
  reloaded, with them a banner offers *Reload* (undoable), *Overwrite* and
  *Keep editing*; an ordinary save never replaces the changed file
  ([transactions.md](transactions.md#files-changed-by-other-programs)).
- **Closing the window** asks when the workflow, the places of its nodes or the
  calibration project are not saved (`Session::has_unsaved_work`); what part of
  the canvas is in view is not work. It offers to close or to keep working, not
  to save.
- **The viewport is not undoable**, and undoing a layout step does not move
  the view to it.
- **Constants exist for serializable types only.** Images and opaque
  extension values must be connected or bound to a workflow input.
- **Structure types come from extensions.** They cannot be defined in the
  editor yet.
- **Progress is counts only**, and results appear when the run finishes. A
  run can be cancelled from the toolbar (verified end to end with a long
  loop, `e2e/cancel-and-conflict.mjs`); nodes observe cancellation between
  steps, and a node that does not poll is not interrupted.
- **Image viewer:** nearest-neighbour previews, 8-bit formats, no overlays,
  no histogram, no side-by-side comparison; pixel values are read from the
  preview, so for a subsampled image they are those of the sampled pixel.
- **Panics are contained only in node execution and expression functions.**
  Such a panic is shown as a failed node. Aborts (stack overflow, out of
  memory) and panics elsewhere in an extension still end or disturb the
  application ([ADR 0017](adr/0017-panic-containment.md)).
- **Extensions are linked at build time.** There is no plugin loading.
- **The installer is unsigned** and has not been tested.
