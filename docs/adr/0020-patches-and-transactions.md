# ADR 0020: Patches are edit commands in a versioned envelope

Status: accepted (Milestone 3.5)

## Context

Since Milestone 2 a client can send several `EditCommand`s as one change
(`Session::transact`) and guard it with the revision it read. Milestone 3
asks for more: a versioned representation a program can write to a file,
references to things the transaction itself creates, a choice between
accepting a draft and requiring a workflow that can run, an evaluation that
changes nothing, and a summary of what changed. It also asks that programs
and the desktop application use the same editing operations.

## Alternatives

1. **A separate patch vocabulary** (`add`, `connect`, … designed for
   programs) translated to edit commands. Two vocabularies to document,
   version and keep equivalent; the first divergence would be a behaviour
   only agents see.
2. **JSON Patch (RFC 6902) on the workflow file.** Generic and already
   specified, but it edits text positions, not meaning: nothing checks that
   a port exists, removing a node leaves dangling connections, and the
   session's guarantees (referential checks, undo, layout) are bypassed.
3. **Edit commands in an envelope** with format, version, expected
   revision, policy and references.

For references: a sigil inside strings (`"$name"`) or an object in place of
the identifier (`{"$ref": "name"}`).

## Decision

Alternative 3. An operation of a patch *is* an `EditCommand`; the envelope
adds what a transaction needs. The session evaluates a patch on a copy of
the workflow (`Session::prepare`) and commits the copy or drops it
(`Session::commit`); the dry run is the same evaluation without the commit,
on `&self`.

- **References are objects**, resolved in the JSON of each operation
  before it is read as a command. A sigil would collide with expression
  syntax (`$node.port`, `@input`, `#variant`) and with string constants;
  an object cannot be mistaken for an identifier.
- **The policy is required.** With a default of `structural` a program
  would commit drafts without having said so; with `executable` it could
  not build anything in steps. Either default hides a decision the author
  of the patch has to make.
- **The summary is a comparison** of the workflow before and after, not a
  log of the operations: it is right for every command, including ones
  added later, and for refactorings that touch many nodes.
- **Refactorings are edit commands** (`extract_subgraph`,
  `rename_variable`). They need to rewrite references inside expression
  text; `ov-expr` gained `Expr::rewrite`, which replaces references by
  their spans and leaves every other character as written.
- **Extraction verifies itself** by compiling the result and refuses when
  a workflow without errors would get one. The rules for what crosses the
  boundary are simple; the compiler is the judge of whether they sufficed.

## Consequences

- Everything a patch can do, the desktop can do with the same command, and
  the reverse. A new edit command is available in patches without further
  work.
- The patch format is coupled to the JSON form of `EditCommand`. Changing
  a command is a change of patch format version 1 and needs the same care
  as a change of the workflow format.
- A patch cannot name a created node inside an expression.
- Evaluating a patch clones the workflow and compiles it once (twice for
  an extraction). Measured in M3.8.

## Open questions

- Patches that address a file by content hash instead of a session
  revision (`ov patch`, M3.6).
- Who made a change: the envelope has no author, and the session keeps no
  audit trail ([ai-native-architecture.md](../ai-native-architecture.md)).
- Whether `executable` should also be able to require the absence of
  warnings.
