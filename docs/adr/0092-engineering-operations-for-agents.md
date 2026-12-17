# ADR 0092: engineering operations for agents, after the baseline

Status: proposed (M9.5 amendment of 2026-12-17; derived request schemas, the first
part, are implemented because the owner authorized that work before approving the
rest)

## Context

The VisA-100 baseline ([results](../../evaluation/benchmarks/visa-100/results/README.md))
ran all eleven stages through the unchanged MCP server. A capable multimodal model
passed 4 of 11, made 715 calls and sent 4.9 M prompt tokens, and built no inspection
workflow. Its most frequent errors were request shapes it could not know: requests
were typed `object`, and their structure was described only by one example per
operation. Beyond that, the agent had no way:

- to build a step in fewer than many calls;
- to know which paths resolve where;
- to know what the build and the permissions allow;
- to turn a model into an inspection;
- to stop researching and build.

Embedding a model in OpenVision does not change any of that. The tools themselves
have to become understandable, efficient and reliable for an agent.

## Alternatives

- **Hand-written schemas per operation**: quick, but they drift from the types that
  read the requests, and there are about 150 operations.
- **A high-level tool per vision problem** ("inspect PCB", "find scratches"): easy
  for one benchmark, useless for the next problem, and it hides the engineering.
- **Prompting the model to plan and stop**: the baseline shows that instructions
  about budgets do not stop a model from researching until the budget is gone.
- **Sending every schema with every tool listing**: the dataset service's complete
  schema is about 100 KB. Sent each turn, it would multiply the baseline's token use.

## Decision

1. **Request schemas are derived from the services' Rust types.** Every type that
   crosses to an agent derives `schemars::JsonSchema` behind a `schema` feature,
   next to `ts`. The same types deserialize the request, so the schema cannot
   drift. A test checks every catalogued example against its derived schema.
   Identifiers carry their pattern and length.
2. **A tool listing stays compact.** `*_operations` with `op` answers with that
   operation's complete schema: its variant, holding only the definitions it
   reaches (88 bytes to 35 KB). Listing the operations as an enum in the
   declarations was tried and dropped: it made every request's declarations 12 %
   larger (7.6 KB), and the declarations were already about half of the baseline's
   prompt tokens.
3. **A refusal says what is wrong.** A request that does not deserialize is checked
   against its operation's schema. The refusal lists each problem: the JSON pointer,
   the kind of problem, what was expected and what was found. The schema stays
   authoritative. A portable projection (no references, `anyOf`, `enum`,
   `nullable`, recursion cut at a depth) serves providers that accept only a subset
   in tool declarations.
4. **Composable operations, not problem-specific tools.** The low-level operations
   stay. A small number of composite operations are added in the shared services:
   - describe many nodes at once;
   - search nodes by input and output type;
   - one validated, atomic workflow transaction;
   - run a document over a versioned dataset;
   - read several intermediate results at once;
   - import images with their annotations;
   - build an inference workflow from a model resource.
   Each keeps revision protection, undo, permissions and resource integrity.
5. **A model becomes an inspection only by explicit decision logic.** The tolerances
   and thresholds are set by a person or by an authorized, recorded experiment. A
   segmentation, detection, classification or anomaly model never silently becomes
   an approved decision.
6. **Typed resource references.** Each reference names the kind, identity, project,
   version or revision, content hash, and the context it resolves in. Old paths keep
   working.
7. **One availability answer.** It states the tools, what the permissions hide and
   what would allow it, absent extensions and dependencies, backends, architectures,
   weights present and missing, and devices. Nothing unavailable is advertised as
   executable.
8. **An engineering task lifecycle that the tool layer enforces.** A task has:
   - an objective and completion conditions that are checked;
   - a plan the agent may revise;
   - state, candidates and evidence;
   - budgets for calls, time, tokens and cost, reported with every result;
   - a guard against repetition.
   The guard refuses a malformed call repeated unchanged, and asks for a plan
   after a run of calls that make no progress. Completion of "build", "train" or
   "evaluate" requires the resource that proves it, or an honest report of why
   there is none.
9. **Evidence integrity.** Claims are tied to resource identities and tool results.
   An image counts as examined only if its pixels were retrieved.
10. **Everything goes to the shared services.** MCP and the embedded assistant get
    the same operations; there is no privileged assistant path.

## Consequences

- Agents learn a request's structure in one call and correct it from one refusal.
  Most of the baseline's 48 `invalid-arguments` should not recur.
- Thirteen crates gain an optional `schema` feature. `ov-agent` enables it, so
  `ov-mcp` and the desktop build with it.
- Schemas show doc comments as descriptions. The comments of request types become
  part of the agent interface and are written for that reader.
- The composite operations, resource references, availability, lifecycle and
  evidence rules are amendments to the specification. They wait for the owner's
  approval before substantial implementation.

## Open questions

- Which providers need the portable projection in practice; this is measured with
  their recorded exchanges (criterion 8), not assumed.
- How far a node search by type should go (generic types, conversions) before it
  becomes a planner.
