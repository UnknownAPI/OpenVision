# ADR 0017 — Containing panics in extension code

Status: accepted (Milestone 2).

## Context

Nodes and expression functions are extension code that the engine calls
in-process. They are required to report failure as a value (`NodeError`,
`FunctionError`), and the workspace denies `unwrap`/`expect` outside tests.
A bug can still panic: an index out of bounds, an arithmetic overflow in a
debug build, a failed `RefCell` borrow, a dependency that panics.

Until now such a panic unwound through `Executor::run` into the host. In the
CLI the process ended with a panic message instead of a report. In the
desktop application it unwound out of the run command, so the run produced
no result at all (what the application did next was never tested; its
documentation said it terminates). In both cases a bug in one node looked
like a crash of OpenVision, and the distinction the engine exists to make —
a failed inspection is not a rejected part, and neither is silence — was
lost.

## Alternatives

1. **Do nothing; document that extensions must not panic.** Honest, but one
   bug in any extension removes every guarantee of the report.
2. **Process or WebAssembly isolation.** The real answer for untrusted or
   unstable extensions: it also contains aborts, stack overflows, memory
   corruption in native dependencies and runaway loops. It is a milestone of
   its own (roadmap, "open extension modes") and excluded from this one.
3. **`catch_unwind` around every call into extension code.** Cheap (no cost
   when nothing panics), safe Rust, and enough to turn a bug into a failed
   node. It contains unwinding panics only.

## Decision

Alternative 3, at the two places where the engine calls extension code
while a run or a compilation is in progress:

- `Node::execute`. A panic becomes a `NodeError` of kind `internal` with the
  message `the node panicked: <panic message>`. The node is `failed`, its
  dependants are `skipped`, unrelated nodes run, published outputs it feeds
  are `invalid` — exactly as for a returned error.
- The implementation of an expression function. A panic becomes an
  evaluation failure (`` `name` panicked``) at the call's position: a failed
  node at run time, an `expression-evaluation` diagnostic when the
  expression is a constant folded by the compiler.

A node instance that panicked is not used again. Its state is whatever the
panic left, and `Node` gives the engine no way to check it. The executor
replaces it with a fresh instance from the node's factory; state a stateful
node had accumulated is lost, as after `Executor::reset` for that node. If
the factory fails or panics too, the node is replaced by a stand-in that
fails every later execution with the original reason.

Values cannot be left half-modified by a panic: inputs are immutable and
shared, and outputs of a panicked node are discarded.

The panic is still printed by the process's panic hook (standard error),
with its location. The engine does not install or replace a hook.

## Consequences

- A panicking node or function is reported like any other failure, in the
  CLI, the test runner, the benchmark command and the desktop application.
- `kind: internal` now covers two things: a node that broke its contract
  (wrong outputs) and a node that panicked. Both are bugs in the node.
- Containment depends on unwinding. A host built with `panic = "abort"`
  gets none; the workspace profiles use the default (`unwind`).
- The engine relies on `AssertUnwindSafe`. That assertion is justified by
  discarding the instance and its outputs; it must be re-examined if nodes
  ever receive mutable access to shared engine state.

Nodes inside a subgraph ([ADR 0019](0019-structured-execution-model.md))
are executed by the same code path as top-level nodes, one nested executor
per call, so their panics are contained in the same way and fail the calling
node with the path of the node that panicked
(`a_panic_inside_a_subgraph_fails_the_call_and_nothing_else`).

`Node::end_run`, called when a run has ended
([state-and-effects.md](../state-and-effects.md#cleanup)), is contained as
well: a panic there is reported as the run diagnostic `cleanup-failed`, the
instance is replaced, and the other nodes are still told
(`a_failing_or_panicking_cleanup_is_reported_and_does_not_stop_the_others`).

Contributions to datasets and studies (formats, stores, checks, analyses,
metrics, transformations, reports, ADR 0066 to 0068) are called contained
(`ov_core::data`): a panic is the error `contribution-panicked`.

Training backends and sample selectors (ADR 0070, 0072) are called through
`ov_core::training::contained` and `SampleSelectors::rate`: a panic is
`training-backend-panicked` or `selector-panicked`. A worker process that
crashes is `worker-ended`.

## Not contained

- Aborts: stack overflow, out of memory, a panic while panicking, a panic
  across an `extern "C"` boundary, `std::process::abort`.
- Code that never returns (an endless loop that ignores cancellation).
- Panics in other calls into extension code: `Extension::register` while
  the registry is built, `NodeFactory::create` in `Executor::new`,
  `Node::reset`, and the `CustomValue` methods (`display`, `inspect`,
  `equals`, `compare`), which run while values are compared, summarised or
  printed. These unwind into the host as before. (Invariant checks and
  overlay draw and move functions are contained by the registry, and so
  are the inference backends' `describe`, `availability`, `devices`,
  `inspect` and `prepare` (`ov_core::inference::contained`); a session's
  `run` happens inside `Node::execute`. `InferenceBackend` and
  `InferenceSession` drops are not contained. `ResourceSource::create` is contained by `ov_engine::create_resource` and `preview_resource` (`extension-panicked`, ADR 0057); the `ResourceCodec` methods are not.)
- Panics on threads an extension starts itself.
- Undefined behaviour in `unsafe` code or native libraries of an extension.

## Open questions

- Should the remaining calls be contained as well? `CustomValue` methods are
  called from many places, including `Display`; a wrapper at each is
  possible but was not needed by any extension so far.
- Should a panic be a distinct `NodeErrorKind`? It would let a host treat
  "the extension is defective" differently from "the node rejected its
  input". Adding a variant changes the serialized report.
- Isolation modes (alternative 2) remain the plan for third-party code.
