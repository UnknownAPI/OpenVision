# ADR 0016 — Typed expressions

Status: accepted (Milestone 2).

## Context

Between two nodes there is often a small computation: a deviation from a
nominal value, a comparison with a tolerance, a choice between two limits.
Expressed with nodes it takes three or four boxes and as many wires; the
graph then shows arithmetic instead of the inspection.

The specification asks for expression bindings that are parsed and
type-checked before execution, whose dependencies are tracked, that are not
reparsed during execution, that extensions can add functions to and that give
meaningful diagnostics. It excludes control flow and scripting.

The properties the rest of the engine already has constrain the design:

- every value has a static type from the registry's type system — named
  scalars, enums, structures, `list<T>`, `optional<T>`, opaque extension
  types, generic signatures with capability constraints (ADR 0013);
- a workflow that compiles has no type errors left for run time;
- a failed computation is *invalid*, never a silently wrong value
  (invariant 9);
- nothing in `ov-core` or `ov-engine` knows a specific node or type
  (invariant 2);
- output is deterministic.

## Alternatives

### An existing expression or scripting library

Considered: `evalexpr`, `fasteval`, `rhai`, and a CEL implementation
(`cel-interpreter`). This assessment is from their documented design, not
from prototypes; none was integrated and measured.

What they have in common is their own value model, checked while evaluating.
To use one, every OpenVision value would be converted in and out at each
evaluation, and the properties above would have to be re-established around
the library rather than by it:

- **Static typing against the registry.** Enum variants, structure fields,
  optionals, generic function signatures and capability constraints would
  need a separate type checker written over the library's syntax tree —
  the larger half of the work — and that checker would have to agree exactly
  with the library's evaluation rules, which it does not control.
- **Arithmetic policy.** Checked integer arithmetic, division by zero and
  non-finite floats as errors are requirements here; each library has its own
  rules (wrapping or panicking integers, `inf`/`NaN` propagation, implicit
  int/float coercions), configurable to different degrees.
- **Diagnostics.** Positions for every sub-expression, several errors per
  expression and messages in the workflow's vocabulary (`@input`,
  `$node.port`) need access to spans the libraries expose unevenly.
- **Scope.** `rhai` is a scripting language with loops, assignment and
  function definitions: exactly what this milestone excludes, to be switched
  off feature by feature. CEL is closest in spirit (non-Turing-complete,
  typed in its specification) but brings its own type universe (messages,
  maps, timestamps, durations) and name resolution rules.
- **Dependencies.** A parser and runtime in the trusted core, with its
  transitive crates, for a language whose grammar fits on a page.

Rejected. The cost is not the parser, which is small either way, but a type
checker that must exist in both designs.

### Expressions as generated node subgraphs

Compile `a + b * c` into hidden add and multiply nodes. Reuses the executor,
but hidden nodes need ids, appear in reports and timings, and need a node per
operator and type; lazy `and`/`if` cannot be expressed in the current
dataflow model at all. Rejected.

### A purpose-built language in its own crate (chosen)

## Decision

- **`ov-expr`**, a new crate between `ov-core` and `ov-engine`. It depends
  on `ov-core` only and has no third-party dependencies beyond `thiserror`.
  It knows types, values and registered functions, but not workflows: names
  are resolved through a `Scope` trait the caller implements.
- **Three phases with separate results.** `parse` (text → syntax tree with
  spans), `check` (tree + scope + registry → `Compiled<R>`: a typed tree whose
  references are caller-defined handles `R`), `evaluate` (typed tree + a
  reader for `R` → value). The engine parses once per compilation, checks
  with handles that name workflow items, and lowers them to plan sources with
  `map_references`; a run only evaluates.
- **A binding, not a node.** `Binding::Expression(text)` (`{"expression":
  "…"}`) is a fifth binding kind next to constant, connection, input and
  variable. It can be bound to an input port or be the source of an execution
  variable. The workflow format version stays 2: a file without expressions
  is unchanged, and Milestone 2 has not been released.
- **References by identifier** with a sigil per namespace: `name` for a
  variable, `@name` for a workflow input, `$node.port` for a node output.
  Variables are the common case and get the bare form.
- **Statically typed, bidirectional checking.** Types flow up; the expected
  type flows down only to give `none`, `#variant`, `{…}` and `[]` a type. The
  only implicit conversions are the registry's, plus plain-to-optional.
- **Total evaluation with explicit failure.** Integer arithmetic is checked,
  `/` always yields a float, division by zero and non-finite results are
  errors. An evaluation error fails the consuming node as `invalid_input`.
- **Functions are registered by extensions** through
  `Registrar::register_function`, with typed, optionally generic signatures
  and overloading within one extension. The standard functions live in
  `ov-std`; `ov-expr` and the engine name none of them.
- **Bounded.** Text length, nesting depth and tree height are limited at
  parse time; there are no loops or recursion in the language.
- **Constant folding** only for expressions that read nothing but constants;
  no other optimisation.

## Consequences

- A second small language to specify, document and keep stable
  ([expressions.md](../expressions.md)). Its grammar is deliberately close to
  what people write in spreadsheets and PLC structured text.
- Expression text is user data in the workflow file. Changing the meaning of
  existing syntax is a breaking change needing a format migration.
- Function implementations receive values that the checker has already
  matched against the signature; a function returning a value of another
  type is caught at evaluation.
- The typed tree is interpreted by a recursive walk. That is slower than
  compiled code and fast enough for scalar logic between image operations;
  it is measured in the benchmark results rather than assumed.
- Identifiers containing `.` or `-` need backquotes. Display names cannot be
  used, which is what makes renaming safe.
- An expression is opaque to the canvas: it draws no edges for the node
  outputs it reads. The dependency is real (it orders execution) and shown in
  the editor, but not as a wire.

## Open questions

- Lambdas for collection functions (`all(items, x => x < limit)`), which
  would remove most remaining reasons to chain collection nodes.
- Whether user functions panicking should be contained per call (see the
  panic-containment review).
- Rewriting expressions when an identifier is changed.
- Drawing dependency edges for `$node.port` references.
