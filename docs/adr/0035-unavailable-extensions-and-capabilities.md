# ADR 0035 — Unavailable extensions and capabilities

Status: accepted (Milestone 6, 2026-12-10)

## Context

OpenCV is optional (ADR 0034). Before this decision, a workflow using an
OpenCV node in a build without OpenCV said only `unknown-node-type`. The
same will happen with ONNX or other inference backends, camera drivers,
GPU backends and third-party extensions: a workflow written in one
installation is opened in another that lacks something. The person, program
or agent needs to know what is missing and why. The workflow must stay
recoverable: nothing about the node may be dropped or replaced, so that
opening it where the dependency exists runs it unchanged.

Already true before this change: the session keeps a node of an unregistered
type in the document and in the layout, and saves it as read. Missing:
what the node needs, in a form a program can read; which extension a node
type comes from when that extension is absent; what a loaded extension
cannot provide here; and outputs of such a node in the editor (only its
bound inputs were drawn, so connections leaving it had no handle).

## Alternatives

1. **An exception for OpenCV**: map `opencv.*` to a message. Rejected: the
   engine would know an extension's identifiers (invariant 2), and it would
   not generalise.
2. **Derive the extension from the node type's namespace** (`acme.vision.*`
   → `acme.vision`). Rejected: identifiers say nothing reliable about their
   owner, and the std library's ids (`std.*`) already differ from its
   extension id (`openvision.std`).
3. **Stub nodes**: register a placeholder node for every unavailable type
   that fails when run. Rejected: a placeholder needs ports and types it
   cannot know for an absent extension; a stub that compiles would let a
   workflow pass validation that cannot run; and it changes what "registered"
   means for every consumer.
4. **Declared capabilities and recorded requirements** (chosen).

## Decision

- **Extensions declare capabilities** (`Registrar::declare_capability`, SDK
  0.4): an identifier, a name, whether it is available, a detail (the version,
  or why not and how to get it), and the node types that come with it. An
  available capability's node types must be registered by the extension; an
  unavailable one's must be registered by nobody. The registry answers
  `unavailable_node(type)` and lists all capabilities
  (`declared_capabilities`); the catalog, `ov nodes` and MCP `search_catalog`
  (kind `capabilities`) show them.
- **Workflows record requirements** (format version 5, `requires`): per
  extension, its version at the time of writing and the node types used.
  Every writer derives it from the registry
  (`ov_engine::requirements::requirements`); entries for node types nobody
  registers here are kept as read. It is information only: it never changes
  a run, and `content_hash` excludes it.
- **The compiler explains a missing node type**
  (`ov_engine::requirements::missing_node_type`) in this order: a capability
  a loaded extension declared unavailable → `capability-unavailable`; an
  extension recorded in `requires` that is not loaded → `extension-missing`;
  a recorded extension that is loaded but no longer provides the type, or
  nothing recorded → `unknown-node-type`. The `Diagnostic` carries a
  structured `missing` part: node type, extension, recorded version,
  capability, reason.
- **Nothing is dropped or replaced**: the node keeps its identifier, type,
  type version, bindings, constants, incoming and outgoing connections, the
  published outputs it feeds, its layout and its requirement. The workflow
  is invalid (it cannot run) and can be edited elsewhere and saved.
- **The desktop draws a placeholder** from what the workflow says: inputs
  from its bindings, outputs from what other nodes and published outputs
  read, and the diagnostic's text. No per-extension frontend code.

## Consequences

- One mechanism for OpenCV now and for ONNX, cameras, GPU backends and
  third-party extensions later: each declares its capability; nothing in
  the engine or the frontend names any of them.
- Example workflows were rewritten in format 5 (`ov migrate --write`); older
  files are migrated in memory as before, with an empty `requires` until they
  are written. A build that predates format 5 refuses such a file with a
  specific error instead of misreading it.
- The SDK version is 0.4.0 (`Diagnostic` gained a field, `Registrar` a
  method).
- `requires` grows only with node types. Types and expression functions from
  an absent extension are reported as unknown without naming it.

## Open questions

- Recording types and functions an extension provides (a struct type in an
  interface, a function in an expression) in `requires`.
- Version ranges: the recorded version is informative; nothing checks
  compatibility of a newer or older extension against it.
- Capabilities that change while running (a camera unplugged, a GPU lost)
  are runtime resources, not declarations; how the two meet is open.
- A placeholder's ports have no types; an editor could keep the last known
  definition in a cache to show them.
