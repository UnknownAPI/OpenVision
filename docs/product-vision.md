# Product vision

OpenVision aims to be a complete, open industrial machine vision platform: a
visual programming IDE, a headless execution engine, an industrial integration
layer and a software engineering environment for vision applications.

## Who it is for

- Vision and automation engineers building inspection, measurement and
  guidance applications.
- Developers who need to extend the platform with their own algorithms,
  devices and protocols.
- Teams that treat vision applications as software: version control, review,
  automated tests, CI and reproducible deployment.
- AI agents acting for any of the above, through structured tools rather
  than the graphical interface.

## Principles

1. **Never limited by the original developers.** Anything missing can be added
   through public extension contracts without forking the core.
2. **One engine everywhere.** The editor, the CLI and the production runtime
   execute workflows with the same engine.
3. **The engine is headless.** No GUI is needed to validate, run, test or
   benchmark a workflow.
4. **Strong, extensible typing.** Connections are type checked; extensions add
   types.
5. **Space and units are architecture.** Coordinate frames, calibration and
   physical units are part of the data model, not UI conventions.
6. **Testing and measurement are product features.** Validation against
   datasets, regression tests and benchmarks are built into the engine.
7. **Open, text-based projects.** Human-readable, versioned, Git-friendly
   files. No opaque binary project formats. Fully offline.
8. **Verified, not theoretical, extensibility.** Every extension contract is
   proven by a working example and automated tests.
9. **AI-native by architecture, independent of AI.** Engineers, developers
   and AI agents operate the platform through the same backend services,
   with the same validation and the same engine. An agent can eventually do
   what an engineer can, without a screen; it is given no shortcut around
   validation, permissions or release gates; and the platform works fully
   without any model ([ai-native-architecture.md](ai-native-architecture.md)).

## Long-term scope

Classical image processing, metrology, pattern matching, code reading, OCR,
AI inference and 3D; control flow, variables, state machines and events;
spatial fixtures and calibration; dataset management and validation reports;
debugging and profiling; standalone runtime export; cameras, PLCs, robots and
fieldbuses; an MCP server and an embedded engineering assistant that build,
explain, test and tune workflows through the same tools, with permissions,
approval and audit.

None of this beyond the first backend slice exists yet. The
[roadmap](roadmap.md) is the authoritative statement of status.
