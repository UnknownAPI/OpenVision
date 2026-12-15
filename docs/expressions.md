# Expressions

An expression computes one value from variables, workflow inputs, node
outputs and functions. It is one of the sources an input port can be bound
to, and one of the sources an execution variable can have.

```json
"inputs": { "value": { "expression": "abs(@measured - nominal) <= tolerance" } }
```

Expressions are for scalar logic and small computations between nodes. They
are not a programming language: there are no statements, assignments, loops,
lambdas or user-defined functions, and an expression cannot change anything.

Everything below is implemented in `crates/ov-expr` (language) and
`ov-engine` (integration) and covered by `crates/ov-expr/tests/expressions.rs`
and `crates/ov-engine/tests/expressions.rs`.

## Life of an expression

1. **Parsed** once per compilation of the workflow. The text is stored in the
   workflow file exactly as written.
2. **Resolved and type-checked** against the workflow: every name must exist,
   every operator and function must accept the types it is given, and the
   result must fit the port or variable. Problems are compile diagnostics
   with the position in the text; a workflow with one does not run.
3. **Lowered** into the execution plan as a typed tree whose references are
   plan sources (a slot, a workflow input, a variable, a constant). An
   expression that reads nothing but constants is evaluated here, once.
4. **Evaluated** when the node (or variable) that owns it is evaluated. No
   text is parsed and no name is looked up during a run
   (`crates/ov-engine/tests/expression_parsing.rs`).

What an expression reads decides scheduling like a connection does: a node
bound to `$a.result * 2` runs after `a`, a variable defined in terms of
another is evaluated after it, and reading something that reads you back is a
`cycle` or `variable-cycle`.

## Syntax

### Literals

| Form | Type |
|---|---|
| `true`, `false` | `core.bool` |
| `42`, `-7` | `core.int` (64-bit signed; a literal out of range is a syntax error) |
| `1.5`, `2.0`, `1e-3` | `core.float` |
| `"text"` with the escapes `\"` `\\` `\n` `\t` | `core.string` |
| `[a, b, c]` | list; the element type is the common type of the elements |
| `none` | the absent value of an optional type (see *Context*) |
| `#variant` | a variant of an enum (see *Context*) |
| `{field: value, …}` | a structure (see *Context*) |

### References

| Form | Refers to |
|---|---|
| `name` | the variable with identifier `name` |
| `@name` | the workflow input `name` |
| `$node.port` | the output `port` of node `node` |

References use **identifiers**, never display names, so renaming a variable's
display name does not touch any expression. An identifier that is not a plain
word (letters, digits and `_`, not starting with a digit, not a keyword) is
written in backquotes: `` `max-width` ``, ``@`raw.gain` ``,
``$`stage-1`.result``.

### Operators

From loosest to tightest binding:

| Operators | Notes |
|---|---|
| `if c then a else b` | only the chosen branch is evaluated |
| `a ?? b` | `a` if the optional `a` is present, else `b`; right-associative |
| `or` | the right side is evaluated only if the left is false |
| `and` | the right side is evaluated only if the left is true |
| `not` | |
| `==` `!=` `<` `<=` `>` `>=` | do not chain: `a < b < c` is a syntax error |
| `+` `-` | `+` also concatenates two strings |
| `*` `/` `%` | |
| unary `-` | |
| `.field`, `[index]`, `f(args)` | |

Parentheses group. `// …` is a comment to the end of the line. Keywords:
`true false none if then else and or not`.

Function names are dot-separated words (`abs`, `acme.gauge.deviation`) and are
always followed by `(`.

## Types

Every expression has a type known before it runs. There is no dynamic typing
and no truthiness: `if count then …` is an error.

- **Arithmetic** needs numbers. Two integers give an integer, except `/`,
  which always gives a float (`7 / 2` is `3.5`; use `floor(a / b)` for an
  integer quotient). An integer next to a float is converted to float.
- **Quantities** (see [type-system.md](type-system.md#quantities-and-units)):
  `+` and `-` take two quantities of one type and give that type; `*` and
  `/` by a number scale a quantity; `/` between two quantities of one type
  gives their ratio as a float; unary `-` negates. Comparison and equality
  take two quantities of one type and compare them in the base unit, so
  `length_a < length_b` is correct whatever units the values carry. Mixing
  types of different dimensions (`length + area`) is a `dimension-mismatch`;
  adding a plain number to a quantity is a `type-mismatch`. Results keep the
  unit of the left operand. There are no quantity literals in expressions:
  quantities come from inputs, variables and node outputs.
- **Comparison** with `<`, `<=`, `>`, `>=` needs two numbers or two values of
  one comparable type (strings compare by Unicode scalar value).
- **Equality** needs two values of one equatable type; an integer and a float
  are compared as floats.
- **Field access** `.name` needs a structure; **indexing** `[i]` needs a list
  and an integer and gives the element type.
- `a ?? b` needs an optional on the left; the result is the plain type.
- The two branches of `if` must have a common type.
- Implicit conversions are those of the type system (`core.int` →
  `core.float`), plus one: a plain value is accepted where an optional of its
  type is expected.

### Context

Three literals have no type of their own and take it from where they stand:

- `none` — where an optional is expected, beside an optional in `==`/`!=`,
  or as one branch of an `if` (which makes the result optional);
- `#variant` — where an enum is expected or beside an enum value:
  `mode == #strict`;
- `{…}` and `[]` — where a structure or list type is expected: the port or
  variable the expression is bound to, a function parameter, a structure
  field. In a structure literal, fields with a default and optional fields may
  be left out.

Without such a context they are an `untyped-expression` error. On a generic
port the port's type follows from the expression, so these literals cannot be
used there unless the type argument is chosen explicitly.

### Functions

A call is resolved at compile time against the registered signatures of the
name: first the signature the argument types match exactly, else the first
they convert to implicitly. Signatures can be generic (`max(a: t, b: t) -> t`)
with capability constraints (`t` must be comparable). The standard functions
are listed in [standard-library.md](standard-library.md#expression-functions);
extensions register their own ([extension-sdk.md](extension-sdk.md)).

## Evaluation failures

An expression never produces a wrong value. Each of the following is an
error:

| Failure | Message contains |
|---|---|
| integer `+ - *`, negation or `%` leaves the 64-bit range | `integer overflow` |
| `/` or `%` by zero (integer or float) | `division by zero` |
| a float result that is infinite or not a number | `not a finite number` |
| a list index outside the list (negative included) | `out of range` |
| a function reports an error | the function's name and message |
| a function returns a value that is not of its declared type, or a non-finite float | the function's name |
| something the expression reads has no value (its node failed) | the reason |

When and how the error surfaces:

- **In a run**, the node whose input the expression feeds fails with kind
  `invalid_input` and the message
  ``input `value`: expression: division by zero (at 2:7)`` (line:column).
  Nodes that depend on it are skipped and published outputs fed by it are
  **invalid** — not rejected. For a variable, every reader of the variable
  fails with ``variable `ratio`: expression: …``; the variable is evaluated at
  most once per run either way.
- **At compile time**, if the expression reads only constants: the diagnostic
  `expression-evaluation` says that the expression always fails.

`and`, `or`, `if` and `??` evaluate only what they need, so
`if @n == 0 then 0 else total / @n` does not fail for `@n == 0`.

## Limits

| Limit | Value | Diagnostic |
|---|---|---|
| length of the text | 4096 bytes | `expression-too-complex` |
| nesting of parentheses, brackets, calls | 32 | `expression-too-complex` |
| height of the expression tree (e.g. a chain of 200 `+`) | 128 | `expression-too-complex` |

Evaluation is recursive over a tree of at most that height and has no loops,
so its cost is bounded by the size of the expression (functions over lists
are linear in the list).

## Diagnostics

All are errors, located at the node and port (or the variable) and carrying a
`span`: the byte range of the affected text. The CLI prints
`(at line:column, `text`)`; the editor converts to UTF-16 offsets and selects
the text.

| Code | Meaning |
|---|---|
| `expression-syntax` | the text is not an expression; common slips from other languages (`=`, `!`, `&&`, `\|\|`) get a hint |
| `expression-too-complex` | a limit above is exceeded |
| `unknown-variable`, `unknown-workflow-input`, `unknown-source-node`, `unknown-output-port` | a reference names nothing |
| `unknown-function` | no function of that name is registered |
| `unknown-field` | the structure has no such field; the message lists its fields |
| `type-mismatch` | an operand, argument or the result has the wrong type |
| `dimension-mismatch` | two quantities of different dimensions are added, subtracted, divided or compared |
| `untyped-expression` | a context-dependent literal without context |
| `expression-evaluation` | a constant expression always fails |

Every problem of an expression is reported in one pass, not only the first.
An expression that reads something which itself has an error (a variable with
an invalid declaration, a node of an unregistered type) is not blamed for it.

## Editing

See [desktop.md](desktop.md#expressions). The editor asks the backend
(`check_expression`) what it makes of a draft while it is typed — type,
problems with positions, what it reads — and sends the text as an ordinary
`set_binding` / `set_variable` command on Apply, so it is one undo step. The
frontend does not parse or type expressions.

Removing or renaming (re-identifying) something an expression names does not
rewrite the expression; it becomes an `unknown-…` diagnostic.

## Trying an expression against the last run

`Session::evaluate_expression` (`ov_engine::evaluate_over`) checks and computes
an expression over the values of the last completed run of the document: the
outputs of its nodes (`$node.port`), its inputs (`@name`, a declared default
where none was given) and its variables. The answer (`ExpressionAnswer`) is the
type and the value, or the problem with its stable code and position; a
failing evaluation keeps the type it was checked to have. Nothing runs and the
document does not change. Before any run the answer is `no-run`. In the
desktop it is in the *Debug* tab while no debug run is active (command
*Evaluate an expression…*); an answer of an older run is marked as such.

## The language as data

`ov nodes --json` and the session's catalog contain `expression_language`:
the operators with their binding strength, a description and an example
each, the literal and reference forms, the keywords and the limits. It is
meant for tools that write expressions — editors and automated agents — and
is checked against the parser by the tests of `ov-expr` (`language.rs`):
every example parses and the listed binding order is the parser's. Functions
are listed separately because they are registered, not built in.

## Not implemented

- Lambdas and higher-order functions (`map`, `filter`, `all(items, x => …)`).
  Collection logic is done with nodes, or with a registered function. A
  predicate `filter` and comprehensions need lambdas, a language change
  that M6.5 investigated and did not make (showcase G6; docs/m6.5-type-system-investigation.md): `count(items, value)`,
  `concat` and per-item outputs summed with `sum` cover the showcase's cases.
- String formatting beyond `+` and `to_string`.
- User-defined functions inside a workflow.
- Named arguments, default arguments, variadic functions.
- Expressions as the source of a published output or as the default of a
  workflow input.
- Edges on the canvas for the node outputs an expression reads; the node shows
  the expression text and the editor lists what it reads.
- Renaming support (updating expressions when an identifier changes).
- Quantity literals (`2.5 mm`) and products of quantities of different
  dimensions (`length * length` as an area); use `std.quantity.*` nodes and
  the generated `<type>.from_number` / `.convert` nodes.
