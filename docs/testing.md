# Testing

Two different things are called "testing" here: tests *of OpenVision* and
tests *of workflows written by users*. (Neither is a spatial fixture — that
is a coordinate-system concept.)

## Testing workflows — implemented

A suite file sits next to the workflow:

```json
{
  "format": "openvision.test",
  "format_version": 1,
  "workflow": "foreground_ratio.ovflow.json",
  "cases": [
    {
      "name": "accepts the sample",
      "inputs": { "image_path": "sample.ppm", "max_ratio": 0.8 },
      "variables": { "tolerance": 0.05 },
      "status": "completed",
      "expect": {
        "foreground_pixels": { "equals": 12 },
        "ratio": { "approx": { "value": 0.75, "tolerance": 1e-12 } },
        "pass": { "equals": true }
      }
    }
  ]
}
```

- `inputs`: literals for workflow inputs, adapted to the declared types.
- `variables` (optional): values for configuration variables of the
  workflow ([variables.md](variables.md)); the others keep their defaults.
  The example suite does not use any.
- `status`: expected run status (`completed` by default, or `failed`,
  `cancelled`).
- `budget` (optional): `max_operations`, `max_loop_iterations`,
  `max_collection_size` for this case; the engine's defaults otherwise.
- `error_kind` (optional): the kind of error (`budget`, `invalid_input`, …)
  that a node of the workflow's own graph must have failed with.
- `error_code` (optional): the stable code of such an error
  (`frame-mismatch`, `localization-failed`, …; see
  [execution-model.md](execution-model.md#node-error-codes)).
- `expect`, per published output:
  - `{"equals": literal}` — valid and exactly equal;
  - `{"approx": {"value", "tolerance"}}` — valid number within tolerance;
  - `"invalid"` — the output is invalid (its source failed or did not run).

Run with `ov test <suite> [--json]`. Exit code 0 if all cases pass, 1 if any
fail, 2 if the suite or workflow cannot be loaded or compiled. The executor is
reset between cases. The library entry point is `ov_engine::run_suite`.

## Testing OpenVision — implemented

| Layer | Where | What |
| --- | --- | --- |
| Contracts | unit tests in `ov-core` | ids, images, values, registry atomicity |
| Nodes | unit tests in `ov-std` and the example extension | each node in isolation via `ExecContext::new` |
| Engine | `crates/ov-engine/tests/engine.rs` | compile diagnostics, ordering, execution, failure propagation, state, custom types, migration of the Milestone-1 file — using a test-defined extension and public APIs only |
| Type system | `crates/ov-engine/tests/types.rs` | enums, lists, optionals, structures, generic nodes, inference, constraints, run-time value checks — through a test extension that depends on `ov-core` only |
| End to end | `crates/ov-cli/tests/cli.rs` | the `ov` binary against `examples/foreground-ratio` and `examples/dimensional-inspection`; a workflow edited and saved by the session gives the same results in the CLI, accepted, rejected and invalid |
| Spatial end to end | `crates/ov-cli/tests/spatial.rs`, `crates/ov-cli/tests/fixtured_inspection.rs` | regions bound to variables and upstream values; the fixtured-inspection suite; one session inspecting image after image with the same results as `ov run`; spatial values in `inspect`/`types`/`run` JSON, patches and the compact projection; a list of regions measured in a loop |
| Editing session | `crates/ov-session` unit tests and `tests/session.rs` | commands, rejection without side effects, revisions, undo/redo, dirtiness, layout persistence and recovery, runs, supersession, image handle lifecycle, preview encoding |
| Desktop adapter | `apps/desktop/src-tauri/src/lib.rs` | the image channel: binary response, size limit, stale/unknown/malformed handles; structured errors |
| Frontend logic | `apps/desktop/src/**/*.test.ts` (Vitest) | preview decoding, literal parsing, viewer geometry, graph projection, the state model |
| Frontend components | `apps/desktop/src/lib/panels/panels.test.ts`, `lib/editors/editors.test.ts` | node library, inspector editing, problems, results, timings, image viewer, toolbar; editors and inspectors generated from type definitions |
| Application | `apps/desktop/e2e/foreground-ratio.mjs`, `e2e/dimensional-inspection.mjs` | the built binary, driven through its web view |

### Frontend tests run on real backend output

The frontend tests never invent backend data. `apps/desktop/src/test/fixtures`
holds the catalog, documents, run results and an encoded image preview,
produced by the real registry and engine in
`crates/ov-cli/tests/frontend_fixtures.rs`. That test fails when a fixture no
longer matches what the backend produces, so the two sides cannot drift
apart unnoticed. `edit-commands.json` goes the other way: the Rust test
deserializes it into `EditCommand`s and frontend tests compare the commands
the components emit with its entries. `expression-checks.json` records what
the backend answers for a handful of expression drafts (valid, misspelt,
unfinished, wrongly typed, cyclic); the test double replays them, so the
expression editor is tested against real diagnostics and positions.

Because nodes are rendered from definitions, "the example extension's node
works without frontend changes" is tested directly: the catalog fixture
contains `example.image.invert`, and no frontend source mentions it outside
tests. One test also renders a node type that exists only in the test.

### End-to-end test of the application

`pnpm e2e` (from `apps/desktop`) starts the built `openvision-studio` binary
on a copy of the example and drives the window through the web view's
debugging protocol — real mouse and keyboard events, real Tauri commands,
the real engine. `foreground-ratio.mjs`, 70 checks: opening a file in the previous format, loading, dynamic nodes, library search, editing
a constant, rejected input, undo/redo, validation and problem navigation,
deleting, connecting by dragging, moving a node, running, results, timings,
selecting and inspecting images, the binary image channel, themes, choosing
an enum variant from a selector built from backend metadata and re-running,
saving (with the backup of the upgraded file), LF line endings, layout in the sidecar only, and finally `ov run` on the
saved file with equal results; then, in a new document, declaring a variable,
binding it, renaming it and overriding it for a run, and writing an
expression: diagnosis while typing, the inferred type, Apply, a run that
publishes its value, undo and redo.

`dimensional-inspection.mjs`, 23 checks, opens the second example: the
library shows the extension's generic and generated nodes; variables of a
structure, an enum and an opaque type are shown with editors built from
their definitions; a run publishes a structure and an opaque value that are
shown part by part; editing a field of the structure constant rejects the
part; a run value of the enum variable changes the verdict; a guard band
wider than the tolerance gives an invalid result, not a rejected one; the
saved file contains the edit but no run values, and `ov run` on it agrees
with what the application shows.

`subgraphs.mjs`, 18 checks, opens a workflow that calls one subgraph twice:
the calls are drawn with the subgraph's interface, the run gives the nested
result, the subgraph is opened from a node, renamed there, a second subgraph
is created from the library, the breadcrumbs lead back, and the saved
workflow, the layout sidecar and `ov run --json` on the saved file agree
with the application.

`branches.mjs`, 28 checks, opens a workflow with an `if` and a `match`: both
are drawn from derived definitions and list their subgraphs; a run marks
the branch that ran; with a divisor of zero the dividing branch does not run
and the run completes; a branch is opened from the node; an `if` is added
from the library with its two subgraphs and removed again by one undo; in
the inspector a case is added to the `match` with a new subgraph and
removed by one undo, its default is given another subgraph and undone, and
the `if` is ordered after the `match`; the saved file and `ov run --json`
agree with the application.

`loops.mjs`, 18 checks, opens `examples/width-tolerances`: the `for_each`
is drawn with the ports derived from its body; a run shows the verdict and
the number of iterations; a changed run value changes the result; the body
is opened from the node; a loop is added from the library with its body and
removed again by one undo; the saved file and `ov run --json` agree with
the application.

`cancel-and-conflict.mjs`, 15 checks: a workflow with a loop of 50 million
iterations is run, its counts grow in the status bar, it is cancelled from
the toolbar, ends as `cancelled` within seconds with an invalid output, and
the next run completes; then the workflow name is edited without saving,
the real `ov patch` changes the file, the window shows the conflict banner
on focus, an ordinary save leaves the patched file untouched, *Reload*
shows the patch, undo brings the local edit back, and saving then writes
it.

`subgraphs.mjs` also selects a node, extracts it into a new subgraph,
checks that the workflow is valid and computes the same result, and undoes
the extraction in one step.

`effects.mjs`, 19 checks, opens `examples/guarded-log`: the `try` lists
body and fallback and has the derived ports; a run in which the body
succeeds and one in which the fallback takes over (a completed run, with
`recovered`); the state variable and its `set` nodes; a `set` node added
from the variable and a `try` from the library, each removed by one undo;
the saved file and `ov run --json` agree with the application.

`components.mjs`, 19 checks, opens `examples/component-inspection`: the
trace as a tree with iterations, a call inside an iteration and the branch
that ran; the results of one iteration and of a call inside it on the
canvas; another iteration chosen from the canvas; an edited specification
that rejects one component; the saved file, `ov run --json` and
`ov run --events --json` agree with the application; an invalid
measurement, from the problem to the node that failed inside the loop.

`spatial.mjs`, 21 checks, opens `examples/fixtured-inspection`: the
verdict of the nominal part, the fixture and the placed regions drawn over
the loaded image, the part-frame `block_roi` edited over the image through
the fixture the run found (`through locate.fixture`): its centre handle is
dragged with the mouse, the saved value stays in frame `part` and equals
the drop point mapped back through the inverse placement, size and angle
are unchanged, the handle is drawn where it was dropped, one undo restores
the value exactly, and a run on the rotated part draws the moved region
through the new fixture; then a rejected part, a rotated part and debris
with the same verdicts as `ov run --json`, and an image without a part
reported as a failed inspection by both.

`roi-editing.mjs` opens `e2e/workflows/roi_editing.ovflow.json` and drags
handles with the mouse: a rectangle moved and resized, with undo and redo;
a rotated rectangle turned to 45° and resized; a circle moved and its
radius changed; the stored value of a `std.rectangle` variable resized;
the wheel zooms about the pointer, a background drag pans, and a handle is
dragged in the zoomed view; at a device-pixel ratio of 2 (emulated) the
canvas has twice the resolution and a drag gives the same values. Each
drag is checked in the saved workflow file and on the canvas (the edit
colour where the handle now is). Handle positions come from the read-only
test interface ([image-viewer.md](image-viewer.md#test-interface)); the
input is real mouse and keyboard events. A wheel event that leaves the
scale unchanged is sent again (at most three times per step, each retry
logged): on the runner one was occasionally lost before reaching the page,
with no known cause; the element under the pointer is logged before.

`large-image.mjs` generates a 6000 × 4000 grey image whose pixel (x, y) is
(7x + 13y) mod 251 and checks, in the built application: the first frame is
an overview of at most 1024 pixels with no tiles; the `1` key shows 100 %
from level-0 tiles of the visible area only (at most 512 × 512 pixels each,
no request for the whole image); the canvas shows a source pixel's exact
value; the readout gives the pixel under the pointer and its value; the
histogram of the visible part has the minimum, maximum and mean of the
formula over the same rectangle; a profile drawn with the mouse has the
formula's values along the line; the arrows pan and `0` fits. It prints the
times it observed (debug build, polling included: indications only).

`vision-studio.mjs` is the Milestone 5 demonstration
([examples/vision-studio](../examples/vision-studio)). It starts the
application with the workflow and its dataset and checks, in the built
application: the dataset given at start is listed with the missing file
marked; showing a sample runs it (accepted, rejected, invalid) and the down
arrow steps to the next one; the three drawing layers are drawn over the
image; histogram minimum and maximum and a profile across the part come from
the source pixels; the comparison shows a second image; the part-frame block
region dragged off the block through the fixture is saved in frame `part`,
rejects the part, and one undo restores it; a batch reports 3 accepted, 2
rejected and 4 invalid with each invalid sample's reason; and a breakpoint
inside the reusable function pauses once in the call for the block and once
in the call for the ring. Every shown sample's file is checked to be the
workflow's run input, and the two narrow comparison panes are checked for
clipped or wrapped status items.

`hidpi.mjs` runs the viewer at device-pixel ratios 1 and 2 (emulated) and at
the ratio the web view gets from the system (`native`: the emulated factor
is removed and `window.devicePixelRatio` is read and printed), each at an
even (1440×900) and an odd (1441×901) window size. Over a generated 160×120
image whose pixel (x, y) is (7x + 13y) mod 251 it checks that the canvas
covers exactly the device pixels of its panel; that at 100 % the image
starts on a device pixel and corners and centre show their source values;
that the readout names the drawn pixel; that after wheel zoom and keyboard
pan the pixel under the pointer is still the one drawn there; that after a
panel resize the image stays exact and nothing is clipped or scrolled
sideways; that handles are drawn where reported and a drag lands at the
drop point and is undone in one step; and that a run overlay is drawn at its
point and picked by a click. Over the vision-studio workflow it drags a
part-frame region through the fixture at ratio 2 and at the native ratio.
On a machine whose display is not scaled, `native` is ratio 1: which ratio
was native is in the scenario's output, and only a run that reports 2 or
more is evidence of a real high-DPI screen.

`datasets.mjs` creates a dataset in the Dataset tab, imports a folder (ids
`s000001`… in file-name order) and a chosen file, checks that each row
scrolled into view gets a thumbnail of its image, classifies and tags
samples (each change is in the manifest at once), filters by tag,
expectation and name, shows a sample (its file becomes the run input and
the workflow runs), runs a batch (4 accepted, 2 rejected, 3 invalid, each
row its own outcome, no expectation changed, no outcome in the manifest),
cancels a batch of 209 samples part way (the rest `cancelled`), and closes
and reopens the dataset. File dialogs cannot be driven through the web
view: a debug build started with `OV_E2E_DEVTOOLS_PORT` and
`OV_E2E_DIALOG_ANSWERS` (a JSON list of answers) takes each dialog's answer
from that list instead (`e2e_dialog_answer`); release builds always show
the dialog.

`graph-editing.mjs` moves a node and undoes and redoes the move, selects two
nodes with Ctrl+click and aligns them (one undo step), frames them as a
group and colours it, adds a note, writes in it and drags it, finds a node
by name, copies and pastes it (and undoes the paste), and saves: groups and
notes are in the layout (version 4) and the workflow file is unchanged.

`compare.mjs` pins an image of a run, runs again and shows the pinned
image under its own handle, opens the comparison pane beside it, checks
that linked views follow zoom and pan and that unlinked ones keep their
view, unpins it, and turns *on change* on: changing a run input runs the
workflow again.

A cancelled run cannot be driven from a test suite; it is covered by
`a_cancelled_component_inspection_is_invalid_and_says_so` and by the
engine tests named in [tracing.md](tracing.md).

It needs WebView2's remote-debugging switch and therefore runs on Windows
only. CI runs every scenario on `windows-latest` (job `Desktop`), each as
its own step that fails the build (a new scenario is `continue-on-error`
until it has passed on the runner; none is at present); a debug build opens the debugging port
from `OV_E2E_DEVTOOLS_PORT`, because wry replaces
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, and the scenarios emulate a
1440×900 viewport (`OV_E2E_VIEWPORT`) at a device scale factor of 1
(`OV_E2E_SCALE`: `1` by default, `2`, or `native` for the system's own; a
scenario can change both with `page.emulate`). `diagnose.mjs` prints why the web
view cannot be reached when it cannot. Native file dialogs cannot be driven this way and are not covered.
Build first: `pnpm tauri build --debug --no-bundle` and `cargo build -p ov-cli`.
Every scenario starts the application with its own WebView2 profile
(`WEBVIEW2_USER_DATA_FOLDER`), so a copy of the application that is already
running does not interfere, and waits until the nodes have been laid out
before it reads text from them.

## Planned

Image and geometry assertions, golden references, dataset-driven validation
with classification statistics (confusion matrix, false accept/reject rates),
measurement statistics (repeatability, reproducibility), fault injection,
simulated devices, performance regression thresholds, exportable reports.
