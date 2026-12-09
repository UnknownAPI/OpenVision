# Variables

Implemented in Milestone 2 (M2.4). Decision record:
[ADR 0015](adr/0015-variables.md).

A variable is a named, typed value that any number of node inputs can be
bound to. Three scopes are **single-assignment**: nothing in a workflow
writes to them and each has exactly one definition. The fourth, `state`
(Milestone 3), is mutable and described in
[state-and-effects.md](state-and-effects.md).

## Scopes

| Scope | Defined by | Lifetime | Typical use |
| --- | --- | --- | --- |
| `constant` | `value` in the workflow file | as long as the workflow | a nominal dimension, a fixed kernel size |
| `configuration` | the caller of a run, else the default `value` | one run; cannot change during it | a tolerance or mode set per product or line |
| `execution` | its `source`, evaluated at most once per run | one run | a name for an intermediate result |
| `state` | its initial `value`, then `set` nodes | one execution of its graph | a count or a best value built up by ordered steps |

Nothing survives a run. State that must persist between runs belongs to
stateful nodes.

## In the workflow file

```json
"variables": {
  "nominal":   { "name": "Nominal", "type": "core.float", "scope": "constant",
                 "value": 10.0, "unit": "mm", "description": "…" },
  "tolerance": { "type": "core.float", "scope": "configuration", "value": 0.5 },
  "upper":     { "type": "core.float", "scope": "execution",
                 "source": { "connection": { "node": "sum", "port": "result" } } }
},
"nodes": {
  "sum": { "type": "std.math.add", "type_version": 1,
           "inputs": { "a": { "variable": "nominal" }, "b": { "variable": "tolerance" } } }
}
```

- The key is the variable's identifier (`VariableId`, same rules as other
  identifiers). Bindings refer to it. `name` is for display only and may be
  changed at any time without touching a binding.
- `type` is any type expression ([type-system.md](type-system.md)).
- `value` is a constant of that type. Required for `constant`; the optional
  default of `configuration`; not allowed for `execution`.
- `source` is a binding (`const`, `connection`, `input`, `variable` or
  `expression`). Required for `execution`; not allowed otherwise. With
  `{"expression": "abs(@measured - nominal)"}` the variable is computed from
  other variables, inputs and node outputs ([expressions.md](expressions.md));
  the result must be of the declared type or convert to it implicitly.
- `unit` and `description` are informational.
- The section is omitted when there are no variables.

## Rules

- A reader is typed by the variable's **declared** type. The value or source
  must fit it: a constant is decoded against it, a source is converted to it
  with the usual implicit conversions (an `int` source for a `float`
  variable). A generic node bound to a variable infers its type parameter
  from the declared type.
- A node that reads a variable runs after every node the variable is
  computed from, directly or through other variables.
- A configuration variable without a default must be supplied, unless its
  type is optional (then it is absent).
- A value supplied for a run must have exactly the declared type and a valid
  shape; only configuration variables can be supplied.
- If a variable cannot be evaluated because its source node failed or did
  not run, its readers are skipped and outputs depending on them are
  invalid — the same as for a connection.

## Supplying configuration

| From | How |
| --- | --- |
| Rust | `RunOptions { variables, .. }` — a map of `VariableId` to `Value` |
| CLI | `ov run <workflow> --set tolerance=0.25` (repeatable; parsed like `--input`) |
| Test suite | `"variables": { "tolerance": 0.25 }` in a case |
| Desktop editor | "Run with" next to the variable; stored in the layout file as `run_variables`, never in the workflow |

## Diagnostics

| Code | When |
| --- | --- |
| `invalid-variable` | the declaration contradicts its scope (a constant without a value, an execution variable without a source, a value where a source belongs or the reverse) |
| `unknown-variable` | a binding or a source names a variable that is not declared; a run supplies one that does not exist |
| `variable-cycle` | variables are defined in terms of each other |
| `cycle` | a node reads a variable that is computed from that node |
| `type-mismatch` | a value, default or source does not fit the declared type; a run supplies a value of another type |
| `missing-variable` (run) | a configuration variable has neither a supplied value nor a default |
| `variable-not-configurable` (run) | a run supplies a value for a constant or execution variable |

Diagnostics about a declaration are located at the variable
(`location.variable`); a wrong binding is located at the node and port.

## Editing

`EditCommand`s ([editing-session.md](editing-session.md)):

- `set_variable { id, variable }` declares or replaces a variable.
- `remove_variable { id }` removes it together with every node input bound
  to it. Another variable computed from it keeps its source and is reported.
- `set_binding` with `{"variable": id}` binds an input; the variable must
  exist.

All of them are undoable like every other edit.

## Not implemented

- Assignment inside an expression. A `state` variable is written by `set`
  nodes only ([state-and-effects.md](state-and-effects.md)).
- Variables shared between workflows, and recipe files.
- Publishing a variable directly: route it through `std.value.identity`.
- Showing variable values of the last run in the editor, other than through
  a node output.
