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

### The shell

`ov-desktop` is an adapter. Each command locks the session, calls one method
and returns its result:

`get_catalog`, `get_document`, `new_document`, `open_document`,
`save_document`, `apply_edit`, `undo`, `redo`, `update_layout`,
`run_workflow`, `cancel_run`, `get_last_run`.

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
- inputs and outputs with their type ids → ports, coloured by a hash of the
  type id (so extension-defined types get a colour too)
- defaults → shown on unbound ports; starting value of a new constant
- capabilities → badges (`stateful`, `non-deterministic`, `side effects`)

The example extension's `example.image.invert` appears and works without the
frontend knowing it exists. `projection.test.ts` goes further and renders a
node type invented inside the test, from a definition alone.

A node whose type is not registered (an extension is missing) is still drawn,
with the ports its bindings mention and an `unknown-node-type` error.

### Extension points

`lib/extensibility/registry.ts` defines four registries, keyed by the same
stable identifiers the backend uses:

| Registry | Key | Contribution |
| --- | --- | --- |
| `nodeRenderers` | node type id | replaces the generic node on the canvas |
| `valueEditors` | data type id | edits a constant of that type |
| `typeInspectors` | data type id | shows a run-time value in the inspector |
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

Details:

- **Preview size.** If the image's longer edge exceeds `max` (4096 by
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
  buffer on a worker thread and dropped after sending. The frontend holds one
  preview — the image on screen.

The same bytes are asserted on both sides: `preview_encoding_matches_…` in
Rust and `decodes the documented byte layout` in TypeScript.

## Limitations

Stated so that nothing here is mistaken for more than it is.

- **Windows only verified.** The application was built and exercised on
  Windows 11. The code has no platform-specific parts and CI is configured to
  build it on Linux, but it has not been run on Linux or macOS, and the CI
  workflow itself has not run yet (nothing has been pushed).
- **Native dialogs are not covered by automation.** Open, Save As and the
  "discard changes?" confirmation use operating-system dialogs, which the
  end-to-end test cannot drive. The logic around them is unit tested with a
  test double.
- **One document, one window.** No tabs, no recent files.
- **No visual grouping, comments, copy/paste, node renaming or alignment
  tools.** The layout format stores positions, viewport, collapsed state and
  run inputs only.
- **Layout changes are not undoable.**
- **Only scalar constants are editable** (bool, int, float, string). Other
  types must be connected or bound to a workflow input.
- **Connections are not validated while dragging.** Any two ports can be
  joined; an incompatible connection is then reported by validation and
  drawn dashed in red.
- **No progress during a run**, and results appear only when it finishes. A
  run can be cancelled; nodes observe cancellation between steps.
- **Image viewer:** nearest-neighbour previews, 8-bit formats, no overlays,
  no histogram, no side-by-side comparison; pixel values are read from the
  preview, so for a subsampled image they are those of the sampled pixel.
- **A panicking node terminates the application** (not contained yet).
- **Extensions are linked at build time.** There is no plugin loading.
- **The installer is unsigned** and has not been tested.
