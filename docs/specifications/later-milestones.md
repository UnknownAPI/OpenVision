# Milestones after 4: specification outline

These are plans, not commitments; each gets a full specification before its
first increment starts. Numbering follows the project plan (see the
[roadmap](../roadmap.md#later-milestones)).

## 4.5 — agent access

MCP adapter over the session and engine (thin: every tool is an existing
command or query), live shared sessions between clients, programmatic
retrieval of intermediate image previews and of spatial context (frames,
fixtures, overlays) from M4. Depends on A1/A2.

## 5 — datasets in the editor and debugging

Basic dataset browsing and image playback; breakpoints and stepping in the
desktop over the existing trace and nested-run model.

## 7 — calibration

Target detection, calibration optimisation, lens distortion, calibration
uncertainty, wizards. Builds on M4 frames, transforms and
`std.calibration`, which M4 limits to a uniform pixel size.

## 8 — datasets

Project manifest, dataset management, dataset-driven validation with
classification and measurement statistics, image and geometry assertions,
reports.

## Devices and runtime

Logical devices with a virtual camera, async nodes, event-driven and
streaming execution, a serializable plan and standalone runtime, first
camera and communication integrations.

## Open extension modes

C ABI plugins, WebAssembly, external-process extensions, Python; frontend
extension points; an extension registry with declared dependencies between
extensions (M4 extensions already refer to `ov-std` types by identifier).
